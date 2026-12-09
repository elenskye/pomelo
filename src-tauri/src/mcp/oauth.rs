//! The sign-in in front of MCP over HTTP (2.1 P5, 站主 12-09: OAuth, 允许 clicked in Pomelo). A minimal OAuth 2.1
//! authorization server for one resource, as MCP's authorization spec asks: discovery (RFC 9728 protected resource,
//! RFC 8414 server metadata), dynamic client registration (RFC 7591, public clients only), the code flow with PKCE
//! S256, refresh tokens. No passwords: `/authorize` shows a page that waits while Pomelo asks (`asks`), and the
//! browser goes back with a code once 允许 is clicked (or `access_denied`).
//! - Kept (youzi.db, `Saved`): the registered clients and the grants (a refresh token's SHA-256 only). In memory only:
//!   what is waiting, codes (5 min, once), access tokens (1 h, SHA-256 keys). Refresh tokens rotate on use.
//! - `auto`: the scratch `pomelo-mcp --http` approves at once (made-up data; no Pomelo to click in).
//! - Times are unix seconds.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WAIT: Duration = Duration::from_secs(600);
const CODE_LIFE: Duration = Duration::from_secs(300);
const ACCESS_LIFE: Duration = Duration::from_secs(3600);
const CLIENTS: usize = 20;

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
}

struct Pending {
    client_id: String,
    name: String,
    redirect_uri: String,
    state: Option<String>,
    challenge: String,
    made: Instant,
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

#[derive(Default)]
pub struct Auth {
    saved: Saved,
    dirty: bool,
    auto: bool,
    pending: HashMap<String, Pending>,
    codes: HashMap<String, Code>,
    access: HashMap<String, Access>,
    raised: Vec<Ask>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn random() -> String {
    let mut b = [0u8; 32];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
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

fn with_params(uri: &str, params: &[(&str, &str)]) -> String {
    let q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect();
    format!("{uri}{}{}", if uri.contains('?') { "&" } else { "?" }, q.join("&"))
}

fn host_of(uri: &str) -> String {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
}

/// https anywhere, http only back to this Mac.
fn redirect_ok(uri: &str) -> bool {
    let host = host_of(uri);
    let bare = host.rsplit_once(':').map_or(host.as_str(), |(h, _)| h);
    uri.starts_with("https://") && !host.is_empty() || uri.starts_with("http://") && ["localhost", "127.0.0.1", "[::1]"].contains(&bare)
}

fn oauth_error(code: &str, text: &str) -> (u16, Value) {
    (400, json!({ "error": code, "error_description": text }))
}

impl Auth {
    pub fn new(saved: Saved, auto: bool) -> Auth {
        Auth { saved, auto, ..Default::default() }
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

    /// RFC 7591, public clients.
    pub fn register(&mut self, body: &[u8]) -> (u16, Value) {
        let Ok(v) = serde_json::from_slice::<Value>(body) else { return oauth_error("invalid_client_metadata", "not JSON") };
        let uris: Vec<String> = v["redirect_uris"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(str::to_string)).collect()).unwrap_or_default();
        if uris.is_empty() || !uris.iter().all(|u| redirect_ok(u)) {
            return oauth_error("invalid_redirect_uri", "redirect_uris: https, or http to localhost");
        }
        let name: String = v["client_name"].as_str().unwrap_or("").chars().take(60).collect();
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

    /// `/authorize?…`: a waiting sign-in's id, or what's wrong (shown on the page, never sent to an unchecked address).
    pub fn authorize(&mut self, query: &str) -> Result<String, String> {
        self.expire();
        let q = form(query);
        let get = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
        let Some(client) = self.saved.clients.iter().find(|c| c.id == get("client_id")) else { return Err("不认识这个连接，重新添加。".into()) };
        let redirect_uri = match get("redirect_uri") {
            "" if client.redirect_uris.len() == 1 => client.redirect_uris[0].clone(),
            u if client.redirect_uris.iter().any(|r| r == u) => u.to_string(),
            _ => return Err("回去的地址不对。".into()),
        };
        if get("response_type") != "code" || get("code_challenge_method") != "S256" || get("code_challenge").len() < 43 {
            return Err("这个连接的登录方式不支持（要 code + PKCE S256）。".into());
        }
        let id = random();
        let ask = Ask { id: id.clone(), name: client.name.clone(), host: host_of(&redirect_uri) };
        self.pending.insert(
            id.clone(),
            Pending { client_id: client.id.clone(), name: client.name.clone(), redirect_uri, state: q.get("state").cloned(), challenge: get("code_challenge").to_string(), made: Instant::now(), decision: None, code: None },
        );
        if self.auto {
            self.answer(&id, true);
        } else {
            self.raised.push(ask);
        }
        Ok(id)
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

    /// What the waiting page polls: `wait`, `go` (to: where the browser goes now, once) or `gone`.
    pub fn status(&mut self, id: &str) -> Value {
        self.expire();
        let Some(p) = self.pending.get(id) else { return json!({ "state": "gone" }) };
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
        let mut v: Vec<(&Instant, Ask)> = self.pending.iter().filter(|(_, p)| p.decision.is_none()).map(|(id, p)| (&p.made, Ask { id: id.clone(), name: p.name.clone(), host: host_of(&p.redirect_uri) })).collect();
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
                let grant = Grant { id: random()[..16].to_string(), client_id: c.client_id, name: c.name, refresh: hash(&refresh), at: now(), used: now() };
                let id = grant.id.clone();
                self.saved.grants.push(grant);
                self.dirty = true;
                (200, self.issue(&id, refresh))
            }
            "refresh_token" => {
                let h = hash(get("refresh_token"));
                let Some(g) = self.saved.grants.iter_mut().find(|g| g.refresh == h) else { return oauth_error("invalid_grant", "refresh_token unknown") };
                if !get("client_id").is_empty() && g.client_id != get("client_id") {
                    return oauth_error("invalid_grant", "client differs");
                }
                let refresh = random();
                g.refresh = hash(&refresh);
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

    /// A bearer token that may read now.
    pub fn check(&mut self, token: &str) -> bool {
        let h = hash(token);
        match self.access.get(&h) {
            Some(a) if a.until > Instant::now() && self.saved.grants.iter().any(|g| g.id == a.grant) => true,
            Some(_) => {
                self.access.remove(&h);
                false
            }
            None => false,
        }
    }

    pub fn grants(&self) -> Vec<Grant> {
        self.saved.grants.iter().map(|g| Grant { refresh: String::new(), ..g.clone() }).collect()
    }

    /// 断开: the grant and its tokens go (the client signs in again).
    pub fn revoke(&mut self, id: &str) {
        self.saved.grants.retain(|g| g.id != id);
        self.access.retain(|_, a| a.grant != id);
        self.dirty = true;
    }

    /// What to keep, when it changed.
    pub fn take_dirty(&mut self) -> Option<Saved> {
        std::mem::take(&mut self.dirty).then(|| self.saved.clone())
    }

    fn expire(&mut self) {
        let t = Instant::now();
        self.pending.retain(|_, p| t.duration_since(p.made) < WAIT);
        self.codes.retain(|_, c| t.duration_since(c.made) < CODE_LIFE);
        self.access.retain(|_, a| a.until > t);
    }
}

/// The page the browser waits on (`/authorize`): it asks `/authorize/status` until Pomelo has answered.
pub fn wait_page(id: &str) -> String {
    format!(
        r#"<!doctype html><html lang="zh"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>柚儿园</title>
<style>body{{font:16px -apple-system,"PingFang SC",sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#fbf7ef;color:#3b352c}}main{{text-align:center}}h1{{font-size:20px;margin:0 0 12px}}p{{margin:0;color:#7a7062}}</style></head>
<body><main><h1>柚儿园</h1><p id="t">在柚儿园里点「允许」</p></main>
<script>const id="{id}";async function poll(){{try{{const r=await fetch("/authorize/status?id="+id,{{cache:"no-store"}});const s=await r.json();if(s.state==="go"){{location.replace(s.to);return}}if(s.state==="gone"){{document.getElementById("t").textContent="过期了，重新连接";return}}}}catch(e){{}}setTimeout(poll,1500)}}poll()</script></body></html>"#
    )
}

pub fn message_page(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    format!(r#"<!doctype html><html lang="zh"><head><meta charset="utf-8"><title>柚儿园</title><style>body{{font:16px -apple-system,"PingFang SC",sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#fbf7ef;color:#3b352c}}</style></head><body><p>{text}</p></body></html>"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register(a: &mut Auth) -> String {
        let (s, v) = a.register(br#"{"client_name":"Muse","redirect_uris":["https://muse.example/cb"]}"#);
        assert_eq!(s, 201, "{v}");
        v["client_id"].as_str().unwrap().to_string()
    }

    fn sign_in(a: &mut Auth, client: &str, allow: bool) -> String {
        let challenge = s256("verifier-0123456789-0123456789-0123456789-abc");
        let id = a.authorize(&format!("response_type=code&client_id={client}&redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256&state=xy%20z", enc("https://muse.example/cb"))).unwrap();
        assert_eq!(a.status(&id)["state"], "wait");
        assert_eq!(a.take_raised(), vec![Ask { id: id.clone(), name: "Muse".into(), host: "muse.example".into() }]);
        assert_eq!(a.asks().len(), 1);
        assert!(a.answer(&id, allow));
        assert!(!a.answer(&id, allow), "once");
        let s = a.status(&id);
        assert_eq!(s["state"], "go");
        assert_eq!(a.status(&id)["state"], "gone", "the code is given once");
        s["to"].as_str().unwrap().to_string()
    }

    #[test]
    fn pkce_and_base64url() {
        // as openssl dgst -sha256 -binary | base64 (url-safe, no padding)
        assert_eq!(s256("dBjftJeZ4CVP-mB92K27uhbUpzEMRDgkh7S3m0NzeRg"), "7O_CLZ6LoiXSCmk0bjdnMavc36uKlzGB-w3MXCItOJM");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(form("a=1+2&b=%E4%B8%AD&c")["b"], "中");
        assert_eq!(form("a=1+2&b=%E4%B8%AD&c")["a"], "1 2");
        assert_eq!(form("a=%zz&b=%4")["a"], "%zz");
        assert_eq!(enc("a b/中"), "a%20b%2F%E4%B8%AD");
    }

    #[test]
    fn signs_in_when_allowed_and_refreshes() {
        let mut a = Auth::new(Saved::default(), false);
        let client = register(&mut a);
        assert!(a.take_dirty().is_some());
        let to = sign_in(&mut a, &client, true);
        assert!(to.starts_with("https://muse.example/cb?code=") && to.ends_with("&state=xy%20z"), "{to}");
        let code = form(to.split_once('?').unwrap().1)["code"].clone();

        // a wrong verifier spends the code
        let body = |v: &str| format!("grant_type=authorization_code&code={code}&client_id={client}&redirect_uri={}&code_verifier={v}", enc("https://muse.example/cb"));
        assert_eq!(a.token(body("wrong").as_bytes()).0, 400);
        let to = sign_in(&mut a, &client, true);
        let code2 = form(to.split_once('?').unwrap().1)["code"].clone();
        let (s, v) = a.token(body("verifier-0123456789-0123456789-0123456789-abc").replace(&code, &code2).as_bytes());
        assert_eq!(s, 200, "{v}");
        let access = v["access_token"].as_str().unwrap().to_string();
        let refresh = v["refresh_token"].as_str().unwrap().to_string();
        assert!(a.check(&access) && !a.check("nope"));
        let saved = a.take_dirty().unwrap();
        assert_eq!(saved.grants.len(), 1);
        assert!(!serde_json::to_string(&saved).unwrap().contains(&refresh), "only its hash is kept");

        // refresh: new tokens, the old ones gone
        let (s, v) = a.token(format!("grant_type=refresh_token&refresh_token={refresh}&client_id={client}").as_bytes());
        assert_eq!(s, 200, "{v}");
        assert!(!a.check(&access) && a.check(v["access_token"].as_str().unwrap()));
        assert_eq!(a.token(format!("grant_type=refresh_token&refresh_token={refresh}").as_bytes()).0, 400);

        // 断开
        let id = a.grants()[0].id.clone();
        assert_eq!(a.grants()[0].refresh, "");
        a.revoke(&id);
        assert!(!a.check(v["access_token"].as_str().unwrap()));
        assert!(a.grants().is_empty());
    }

    #[test]
    fn refused_and_checked() {
        let mut a = Auth::new(Saved::default(), false);
        let client = register(&mut a);
        let to = sign_in(&mut a, &client, false);
        assert_eq!(to, "https://muse.example/cb?error=access_denied&state=xy%20z");
        let c = s256("v");
        assert!(a.authorize(&format!("response_type=code&client_id=nope&code_challenge={c}&code_challenge_method=S256")).is_err());
        assert!(a.authorize(&format!("response_type=code&client_id={client}&redirect_uri=https%3A%2F%2Fevil.example%2Fcb&code_challenge={c}&code_challenge_method=S256")).is_err());
        assert!(a.authorize(&format!("response_type=code&client_id={client}&code_challenge={c}&code_challenge_method=plain")).is_err());
        assert_eq!(a.register(br#"{"redirect_uris":["http://evil.example/cb"]}"#).0, 400);
        assert_eq!(a.register(br#"{"redirect_uris":["http://127.0.0.1:3000/cb"]}"#).0, 201);
        assert_eq!(a.token(b"grant_type=password").0, 400);
        // the scratch server approves at once
        let mut auto = Auth::new(Saved::default(), true);
        let client = register(&mut auto);
        let id = auto.authorize(&format!("response_type=code&client_id={client}&code_challenge={c}&code_challenge_method=S256")).unwrap();
        assert!(auto.take_raised().is_empty());
        assert_eq!(auto.status(&id)["state"], "go");
    }

    #[test]
    fn clients_are_capped_keeping_those_signed_in() {
        let mut a = Auth::new(Saved::default(), true);
        let first = register(&mut a);
        let to = {
            let c = s256("verifier-0123456789-0123456789-0123456789-abc");
            let id = a.authorize(&format!("response_type=code&client_id={first}&code_challenge={c}&code_challenge_method=S256")).unwrap();
            a.status(&id)["to"].as_str().unwrap().to_string()
        };
        let code = form(to.split_once('?').unwrap().1)["code"].clone();
        assert_eq!(a.token(format!("grant_type=authorization_code&code={code}&code_verifier=verifier-0123456789-0123456789-0123456789-abc").as_bytes()).0, 200);
        for _ in 0..CLIENTS + 5 {
            register(&mut a);
        }
        assert_eq!(a.saved.clients.len(), CLIENTS);
        assert!(a.saved.clients.iter().any(|c| c.id == first));
    }
}
