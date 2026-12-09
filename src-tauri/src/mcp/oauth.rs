//! The sign-in in front of MCP over HTTP (2.1 P5, 站主 12-09: OAuth, 允许 clicked in Pomelo). A minimal OAuth 2.1
//! authorization server for one resource, as MCP's authorization spec asks: discovery (RFC 9728 protected resource,
//! RFC 8414 server metadata), dynamic client registration (RFC 7591, public clients only), the code flow with PKCE
//! S256, refresh tokens. No passwords: `/authorize` shows a page that waits while Pomelo asks (`asks`), and the
//! browser goes back with a code once 允许 is clicked (or `access_denied`).
//! - Hardened (2.1 审核收尾, 站主 12-09): `/register` and `/authorize` are taken only in the 连接 window the 站主 opens in
//!   Pomelo (`open`: `WINDOW`, a few registrations, ONE authorize; then it shuts); outside it they are refused without
//!   asking, raising or keeping anything. The waiting page and Pomelo's ask show the same 4-digit pairing code. Only
//!   Muse's callback host (`MUSE_HOSTS`, from P5's registration) is taken, https, no userinfo / port / fragment. The
//!   code goes back only to the browser that asked (a cookie set by `/authorize`, checked by `/authorize/status`).
//!   Sign-in paths are rate limited (`PER_MINUTE`).
//! - Kept (youzi.db, `Saved`): the registered clients and the grants (refresh tokens' SHA-256 only, the current and the
//!   one before). In memory only: what is waiting, codes (5 min, once), access tokens (1 h, SHA-256 keys). Refresh tokens
//!   rotate on use; the one before used again (stolen) ends the whole grant; a grant ends unused `IDLE` or after `LIFE`.
//! - Saving: `take_dirty` gives the state with a ticket (`TICKET`, rising across runs); the writer keeps only a newer
//!   ticket than the last written (`Saver`), so an older snapshot never lands after a revoke. `close` (the server
//!   stopping) gives no more snapshots.
//! - `auto`: the scratch `pomelo-mcp --http` approves at once, no window, any https callback (made-up data).
//! - Times are unix seconds.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the 连接 window stays open.
pub const WINDOW: Duration = Duration::from_secs(120);
/// How long a sign-in waits for 允许.
const WAIT: Duration = Duration::from_secs(300);
const CODE_LIFE: Duration = Duration::from_secs(300);
const ACCESS_LIFE: Duration = Duration::from_secs(3600);
const CLIENTS: usize = 20;
/// Registrations taken in one window (a client retrying).
const REGISTERS: u8 = 3;
/// Sign-ins waiting at once.
const PENDING_MAX: usize = 1;
/// `/register`, `/authorize`, `/token` together, a minute.
const PER_MINUTE: usize = 30;
/// A grant unused this long, or this old, ends (seconds).
const IDLE: i64 = 30 * 86_400;
const LIFE: i64 = 90 * 86_400;
/// Where Muse's browser goes back to: P5's registration was `https://agent.meta.ai/api/hatch/oauth/callback`.
pub const MUSE_HOSTS: [&str; 1] = ["agent.meta.ai"];
/// The cookie binding `/authorize/status` to the browser that asked.
pub const COOKIE: &str = "pomelo_wait";

static TICKET: AtomicU64 = AtomicU64::new(0);

/// A rising number for each snapshot written (`Saver`).
pub fn ticket() -> u64 {
    TICKET.fetch_add(1, Ordering::SeqCst) + 1
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub id: String,
    pub client_id: String,
    pub name: String,
    /// SHA-256 (hex) of the refresh token.
    pub refresh: String,
    /// SHA-256 of the refresh token before it (used again: stolen, the grant ends).
    #[serde(default)]
    pub prev: String,
    pub at: i64,
    pub used: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub clients: Vec<Client>,
    pub grants: Vec<Grant>,
}

/// A sign-in waiting for 允许 (what Pomelo shows).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ask {
    pub id: String,
    /// The client's own name (it says it).
    pub name: String,
    /// Where the browser goes back to.
    pub host: String,
    /// The 4 digits the waiting page shows too.
    pub pair: String,
}

/// A sign-in started: its id, the pairing code, the cookie for the browser that asked.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub id: String,
    pub pair: String,
    pub cookie: String,
}

struct Pending {
    client_id: String,
    name: String,
    redirect_uri: String,
    state: Option<String>,
    challenge: String,
    made: Instant,
    pair: String,
    /// SHA-256 of the cookie given to the browser that asked.
    cookie: String,
    decision: Option<bool>,
    /// The code made when allowed (given once, through `status`).
    code: Option<String>,
}

struct Code {
    client_id: String,
    redirect_uri: String,
    challenge: String,
    name: String,
    made: Instant,
}

struct Access {
    grant: String,
    until: Instant,
}

struct Window {
    until: Instant,
    registers: u8,
}

#[derive(Default)]
pub struct Auth {
    saved: Saved,
    dirty: bool,
    closed: bool,
    auto: bool,
    window: Option<Window>,
    hits: VecDeque<Instant>,
    pending: HashMap<String, Pending>,
    codes: HashMap<String, Code>,
    access: HashMap<String, Access>,
    raised: Vec<Ask>,
}

/// Snapshots written in ticket order: an older one than the last written is dropped.
#[derive(Debug, Default)]
pub struct Saver {
    last: u64,
}

impl Saver {
    pub fn take(&mut self, ticket: u64) -> bool {
        if ticket <= self.last {
            return false;
        }
        self.last = ticket;
        true
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// 32 random bytes, hex. No randomness: no token at all (never zeros).
pub fn random() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("no randomness from the system");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 4 digits.
fn pair_code() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("no randomness from the system");
    format!("{:04}", u32::from_le_bytes(b) % 10_000)
}

fn hash(s: &str) -> String {
    crate::youzi::pdf::sha256_hex(s.as_bytes())
}

/// base64url without padding (PKCE S256: BASE64URL(SHA256(verifier))).
pub fn b64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn s256(verifier: &str) -> String {
    let hex = hash(verifier);
    let bytes: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap_or(0)).collect();
    b64url(&bytes)
}

/// `a=1&b=%E4%B8%AD` → pairs (`+` is a space).
pub fn form(s: &str) -> HashMap<String, String> {
    fn dec(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                        Ok(v) => {
                            out.push(v);
                            i += 2;
                        }
                        Err(_) => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    s.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, ""))).map(|(k, v)| (dec(k), dec(v))).collect()
}

pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `name=value` of a `Cookie` header.
pub fn cookie(header: &str, name: &str) -> Option<String> {
    header.split(';').filter_map(|p| p.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

fn with_params(uri: &str, params: &[(&str, &str)]) -> String {
    let q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect();
    format!("{uri}{}{}", if uri.contains('?') { "&" } else { "?" }, q.join("&"))
}

/// The authority of a URI (`user@host:port`).
fn authority(uri: &str) -> &str {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

fn host_of(uri: &str) -> String {
    authority(uri).to_ascii_lowercase()
}

/// Muse's (`hosts`): https to one of them, no userinfo, port or fragment. None (the scratch server): https anywhere,
/// http only back to this Mac; never userinfo or a fragment.
fn redirect_ok(uri: &str, hosts: Option<&[&str]>) -> bool {
    let auth = authority(uri).to_ascii_lowercase();
    if auth.is_empty() || auth.contains('@') || uri.contains('#') || uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match hosts {
        Some(hosts) => uri.starts_with("https://") && hosts.contains(&auth.as_str()),
        None => {
            let bare = auth.rsplit_once(':').map_or(auth.as_str(), |(h, _)| h);
            uri.starts_with("https://") || uri.starts_with("http://") && ["localhost", "127.0.0.1", "[::1]"].contains(&bare)
        }
    }
}

fn oauth_error(code: &str, text: &str) -> (u16, Value) {
    (400, json!({ "error": code, "error_description": text }))
}

fn refused(status: u16, code: &str, text: &str) -> (u16, Value) {
    (status, json!({ "error": code, "error_description": text }))
}

impl Auth {
    pub fn new(saved: Saved, auto: bool) -> Auth {
        Auth { saved, auto, ..Default::default() }
    }

    fn hosts(&self) -> Option<&'static [&'static str]> {
        (!self.auto).then_some(&MUSE_HOSTS[..])
    }

    /// RFC 9728: the resource and who signs in for it.
    pub fn resource_metadata(base: &str) -> Value {
        json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base], "bearer_methods_supported": ["header"], "resource_name": "柚儿园" })
    }

    /// RFC 8414.
    pub fn server_metadata(base: &str) -> Value {
        json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "scopes_supported": ["read"],
        })
    }

    /// 连接 clicked: the window opens (a waiting sign-in not yet answered goes). Its seconds.
    pub fn open(&mut self) -> u64 {
        self.pending.retain(|_, p| p.decision.is_some());
        self.raised.clear();
        self.window = Some(Window { until: Instant::now() + WINDOW, registers: 0 });
        WINDOW.as_secs()
    }

    /// The window's seconds left (0: shut).
    pub fn window_left(&mut self) -> u64 {
        self.expire();
        self.window.as_ref().map_or(0, |w| w.until.saturating_duration_since(Instant::now()).as_secs().max(1))
    }

    /// Too many sign-in requests this minute.
    fn limited(&mut self) -> bool {
        let t = Instant::now();
        while self.hits.front().is_some_and(|h| t.duration_since(*h) >= Duration::from_secs(60)) {
            self.hits.pop_front();
        }
        if self.hits.len() >= PER_MINUTE {
            return true;
        }
        self.hits.push_back(t);
        false
    }

    /// RFC 7591, public clients; only in the window.
    pub fn register(&mut self, body: &[u8]) -> (u16, Value) {
        self.expire();
        if self.limited() {
            return refused(429, "slow_down", "too many requests");
        }
        if !self.auto {
            match self.window.as_mut() {
                Some(w) if w.registers < REGISTERS => w.registers += 1,
                _ => return refused(403, "access_denied", "not now: click 连接 in Pomelo first"),
            }
        }
        let Ok(v) = serde_json::from_slice::<Value>(body) else { return oauth_error("invalid_client_metadata", "not JSON") };
        let uris: Vec<String> = v["redirect_uris"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(str::to_string)).collect()).unwrap_or_default();
        if uris.is_empty() || !uris.iter().all(|u| redirect_ok(u, self.hosts())) {
            return oauth_error("invalid_redirect_uri", "redirect_uris: not one this server takes");
        }
        let name: String = v["client_name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(60).collect();
        let client = Client { id: random()[..32].to_string(), name: if name.trim().is_empty() { host_of(&uris[0]) } else { name }, redirect_uris: uris, at: now() };
        // past CLIENTS, the oldest without a grant goes
        while self.saved.clients.len() >= CLIENTS {
            let Some(i) = self.saved.clients.iter().position(|c| !self.saved.grants.iter().any(|g| g.client_id == c.id)) else { break };
            self.saved.clients.remove(i);
        }
        self.saved.clients.push(client.clone());
        self.dirty = true;
        (
            201,
            json!({
                "client_id": client.id,
                "client_id_issued_at": client.at,
                "client_name": client.name,
                "redirect_uris": client.redirect_uris,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
            }),
        )
    }

    /// `/authorize?…`: the sign-in waiting, or (status, what's wrong) shown on the page, never sent to an unchecked
    /// address. Out of the window: refused, nothing raised. The first good one shuts the window.
    pub fn authorize(&mut self, query: &str) -> Result<Waiting, (u16, String)> {
        self.expire();
        if self.limited() {
            return Err((429, "太频繁了".into()));
        }
        if !self.auto && self.window.is_none() {
            return Err((403, "先在柚儿园里点「连接」".into()));
        }
        if self.pending.values().filter(|p| p.decision.is_none()).count() >= PENDING_MAX {
            return Err((403, "已经有一个在等了".into()));
        }
        let q = form(query);
        let get = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
        let Some(client) = self.saved.clients.iter().find(|c| c.id == get("client_id")) else { return Err((400, "不认识这个连接，重新添加。".into())) };
        let redirect_uri = match get("redirect_uri") {
            "" if client.redirect_uris.len() == 1 => client.redirect_uris[0].clone(),
            u if client.redirect_uris.iter().any(|r| r == u) => u.to_string(),
            _ => return Err((400, "回去的地址不对。".into())),
        };
        if !redirect_ok(&redirect_uri, self.hosts()) {
            return Err((400, "回去的地址不对。".into()));
        }
        if get("response_type") != "code" || get("code_challenge_method") != "S256" || get("code_challenge").len() < 43 {
            return Err((400, "这个连接的登录方式不支持（要 code + PKCE S256）。".into()));
        }
        let (id, pair, cookie) = (random(), pair_code(), random());
        let ask = Ask { id: id.clone(), name: client.name.clone(), host: host_of(&redirect_uri), pair: pair.clone() };
        self.pending.insert(
            id.clone(),
            Pending {
                client_id: client.id.clone(),
                name: client.name.clone(),
                redirect_uri,
                state: q.get("state").cloned(),
                challenge: get("code_challenge").to_string(),
                made: Instant::now(),
                pair: pair.clone(),
                cookie: hash(&cookie),
                decision: None,
                code: None,
            },
        );
        self.window = None;
        if self.auto {
            self.answer(&id, true);
        } else {
            self.raised.push(ask);
        }
        Ok(Waiting { id, pair, cookie })
    }

    /// 允许 / 拒绝 from Pomelo; false: nothing waiting by that id.
    pub fn answer(&mut self, id: &str, allow: bool) -> bool {
        self.expire();
        let Some(p) = self.pending.get_mut(id) else { return false };
        if p.decision.is_some() {
            return false;
        }
        p.decision = Some(allow);
        if allow {
            let code = random();
            self.codes.insert(hash(&code), Code { client_id: p.client_id.clone(), redirect_uri: p.redirect_uri.clone(), challenge: p.challenge.clone(), name: p.name.clone(), made: Instant::now() });
            p.code = Some(code);
        }
        true
    }

    /// What the waiting page polls: `wait`, `go` (to: where the browser goes now, once) or `gone`. Only for the
    /// browser that asked (its cookie); anyone else hears `gone` and changes nothing.
    pub fn status(&mut self, id: &str, cookie: Option<&str>) -> Value {
        self.expire();
        let Some(p) = self.pending.get(id).filter(|p| cookie.is_some_and(|c| hash(c) == p.cookie)) else { return json!({ "state": "gone" }) };
        let state = p.state.clone();
        let to = match (p.decision, &p.code) {
            (None, _) => return json!({ "state": "wait" }),
            (Some(true), Some(code)) => {
                let mut ps = vec![("code", code.as_str())];
                if let Some(s) = &state {
                    ps.push(("state", s));
                }
                with_params(&p.redirect_uri, &ps)
            }
            _ => {
                let mut ps = vec![("error", "access_denied")];
                if let Some(s) = &state {
                    ps.push(("state", s));
                }
                with_params(&p.redirect_uri, &ps)
            }
        };
        self.pending.remove(id);
        json!({ "state": "go", "to": to })
    }

    /// The sign-ins waiting for 允许.
    pub fn asks(&mut self) -> Vec<Ask> {
        self.expire();
        let mut v: Vec<(&Instant, Ask)> = self
            .pending
            .iter()
            .filter(|(_, p)| p.decision.is_none())
            .map(|(id, p)| (&p.made, Ask { id: id.clone(), name: p.name.clone(), host: host_of(&p.redirect_uri), pair: p.pair.clone() }))
            .collect();
        v.sort_by_key(|(m, _)| **m);
        v.into_iter().map(|(_, a)| a).collect()
    }

    /// Asks raised since the last call (Pomelo tells its window).
    pub fn take_raised(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.raised)
    }

    /// The token endpoint (a form; JSON taken too).
    pub fn token(&mut self, body: &[u8]) -> (u16, Value) {
        self.expire();
        if self.limited() {
            return refused(429, "slow_down", "too many requests");
        }
        let text = String::from_utf8_lossy(body);
        let p: HashMap<String, String> = match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(o)) => o.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect(),
            _ => form(&text),
        };
        let get = |k: &str| p.get(k).map(String::as_str).unwrap_or("");
        match get("grant_type") {
            "authorization_code" => {
                let Some(c) = self.codes.remove(&hash(get("code"))) else { return oauth_error("invalid_grant", "code unknown, used or expired") };
                if c.client_id != get("client_id") && !get("client_id").is_empty() || (!get("redirect_uri").is_empty() && c.redirect_uri != get("redirect_uri")) {
                    return oauth_error("invalid_grant", "client or redirect_uri differs");
                }
                if s256(get("code_verifier")) != c.challenge {
                    return oauth_error("invalid_grant", "code_verifier");
                }
                let refresh = random();
                let grant = Grant { id: random()[..16].to_string(), client_id: c.client_id, name: c.name, refresh: hash(&refresh), prev: String::new(), at: now(), used: now() };
                let id = grant.id.clone();
                self.saved.grants.push(grant);
                self.dirty = true;
                (200, self.issue(&id, refresh))
            }
            "refresh_token" => {
                let h = hash(get("refresh_token"));
                if get("refresh_token").is_empty() {
                    return oauth_error("invalid_grant", "refresh_token unknown");
                }
                // the one before, again: someone else has it; the grant ends for both
                if let Some(id) = self.saved.grants.iter().find(|g| g.prev == h).map(|g| g.id.clone()) {
                    self.revoke(&id);
                    return oauth_error("invalid_grant", "refresh_token reused");
                }
                let Some(g) = self.saved.grants.iter_mut().find(|g| g.refresh == h) else { return oauth_error("invalid_grant", "refresh_token unknown or expired") };
                if !get("client_id").is_empty() && g.client_id != get("client_id") {
                    return oauth_error("invalid_grant", "client differs");
                }
                let refresh = random();
                g.prev = std::mem::replace(&mut g.refresh, hash(&refresh));
                g.used = now();
                let id = g.id.clone();
                self.dirty = true;
                self.access.retain(|_, a| a.grant != id);
                (200, self.issue(&id, refresh))
            }
            _ => oauth_error("unsupported_grant_type", "authorization_code or refresh_token"),
        }
    }

    fn issue(&mut self, grant: &str, refresh: String) -> Value {
        let access = random();
        self.access.insert(hash(&access), Access { grant: grant.to_string(), until: Instant::now() + ACCESS_LIFE });
        json!({ "access_token": access, "token_type": "Bearer", "expires_in": ACCESS_LIFE.as_secs(), "refresh_token": refresh, "scope": "read" })
    }

    /// A bearer token that may read now: its grant.
    pub fn check(&mut self, token: &str) -> Option<String> {
        self.expire();
        let h = hash(token);
        let a = self.access.get(&h)?;
        if self.saved.grants.iter().any(|g| g.id == a.grant) {
            return Some(a.grant.clone());
        }
        self.access.remove(&h);
        None
    }

    pub fn grants(&mut self) -> Vec<Grant> {
        self.expire();
        self.saved.grants.iter().map(|g| Grant { refresh: String::new(), prev: String::new(), ..g.clone() }).collect()
    }

    /// 断开: the grant and its tokens go (the client signs in again).
    pub fn revoke(&mut self, id: &str) {
        self.saved.grants.retain(|g| g.id != id);
        self.access.retain(|_, a| a.grant != id);
        self.dirty = true;
    }

    /// What to keep, when it changed, with its ticket (`Saver`). None once closed.
    pub fn take_dirty(&mut self) -> Option<(u64, Saved)> {
        if self.closed {
            return None;
        }
        std::mem::take(&mut self.dirty).then(|| (ticket(), self.saved.clone()))
    }

    /// The server stopped: nothing more is kept from it (a request still running can't write an old state back).
    pub fn close(&mut self) {
        self.closed = true;
        self.window = None;
    }

    fn expire(&mut self) {
        let t = Instant::now();
        if self.window.as_ref().is_some_and(|w| w.until <= t) {
            self.window = None;
        }
        self.pending.retain(|_, p| t.duration_since(p.made) < WAIT);
        self.codes.retain(|_, c| t.duration_since(c.made) < CODE_LIFE);
        self.access.retain(|_, a| a.until > t);
        let n = now();
        let before = self.saved.grants.len();
        self.saved.grants.retain(|g| n - g.used < IDLE && n - g.at < LIFE);
        if self.saved.grants.len() != before {
            let alive: Vec<String> = self.saved.grants.iter().map(|g| g.id.clone()).collect();
            self.access.retain(|_, a| alive.contains(&a.grant));
            self.dirty = true;
        }
    }
}

/// The page the browser waits on (`/authorize`): the pairing code; it asks `/authorize/status` until Pomelo has answered.
pub fn wait_page(id: &str, pair: &str) -> String {
    format!(
        r#"<!doctype html><html lang="zh"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>柚儿园</title>
<style>body{{font:16px -apple-system,"PingFang SC",sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#fbf7ef;color:#3b352c}}main{{text-align:center}}h1{{font-size:20px;margin:0 0 16px}}#c{{font:600 44px ui-monospace,Menlo,monospace;letter-spacing:.3em;margin:0 0 12px}}p{{margin:0;color:#7a7062}}</style></head>
<body><main><h1>柚儿园</h1><p id="c">{pair}</p><p id="t"></p></main>
<script>const id="{id}";async function poll(){{try{{const r=await fetch("/authorize/status?id="+id,{{cache:"no-store",credentials:"same-origin"}});const s=await r.json();if(s.state==="go"){{location.replace(s.to);return}}if(s.state==="gone"){{document.getElementById("c").style.opacity=".3";document.getElementById("t").textContent="过期了";return}}}}catch(e){{}}setTimeout(poll,1500)}}poll()</script></body></html>"#
    )
}

pub fn message_page(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    format!(r#"<!doctype html><html lang="zh"><head><meta charset="utf-8"><title>柚儿园</title><style>body{{font:16px -apple-system,"PingFang SC",sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#fbf7ef;color:#3b352c}}</style></head><body><p>{text}</p></body></html>"#)
}

#[cfg(test)]
mod tests;
