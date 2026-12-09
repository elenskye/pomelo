//! Muse over HTTP, served by Pomelo itself (2.1 P5, requirements「只读 MCP」): with Muse's switch on (youzi.db
//! `mcp::REMOTE`, off by default) Pomelo serves `http.rs` (behind `oauth.rs`) on 127.0.0.1 and, in the real app, runs a
//! Cloudflare named tunnel to it at the 域名 set in the 手册 (`HOST`). Off, or Pomelo quitting, stops both.
//! - The tunnel is `cloudflared` (Homebrew's), named `TUNNEL`, under the login `cloudflared tunnel login` left in
//!   ~/.cloudflared: on each start it is made if missing and its DNS route set to the 域名, then
//!   `cloudflared tunnel run --url http://127.0.0.1:<port> pomelo`. "on" once cloudflared says a connection is registered.
//!   A cloudflared left by a Pomelo that died is stopped first (its pid in `<data dir>/mcp-tunnel.pid`).
//! - The dev build, tests and scratch data dirs serve on another port and run no tunnel, unless `POMELO_MCP_TUNNEL=quick`
//!   (a scratch run trying Muse: a temporary trycloudflare.com address, no login needed).
//! - Sign-ins: `允许` is asked in Pomelo's window (event `mcp-ask`, the window brought forward; `youzi_mcp_answer`).
//!   Clients and grants are kept in youzi.db (`SAVED`; a setting: no undo); 断开 is `youzi_mcp_revoke`.
//! - Locks: the server thread takes the `Http` lock, lets go, then writes youzi.db; commands do one at a time too.

use super::http::{self, Http};
use super::oauth::{Ask, Auth, Saved};
use crate::youzi::{store, Mode};
use crate::AppState;
use serde::Serialize;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// youzi.db pref: the 域名 the tunnel answers at (`mcp.example.com`).
pub const HOST: &str = "mcp.remote.host";
/// youzi.db pref: the sign-in's clients and grants (`oauth::Saved`).
pub const SAVED: &str = "mcp.remote.auth";
pub const EVENT: &str = "mcp-ask";
const TUNNEL: &str = "pomelo";
const REAL_PORT: u16 = 8765;
const SCRATCH_PORT: u16 = 8766;
const PID_FILE: &str = "mcp-tunnel.pid";
const CLOUDFLARED: [&str; 2] = ["/opt/homebrew/bin/cloudflared", "/usr/local/bin/cloudflared"];
const QUICK_ENV: &str = "POMELO_MCP_TUNNEL";

#[derive(Default)]
struct Tunnel {
    child: Option<Child>,
    /// Setting up or connecting.
    starting: bool,
    connected: bool,
    /// The address a quick tunnel was given.
    quick_url: Option<String>,
    error: Option<String>,
    tail: VecDeque<String>,
}

#[derive(Default)]
struct Inner {
    server: Option<Arc<tiny_http::Server>>,
    thread: Option<std::thread::JoinHandle<()>>,
    http: Option<Arc<Mutex<Http>>>,
    error: Option<String>,
    /// Bumped by each start, so an old start's tunnel thread knows it is stale.
    run: u64,
}

pub struct Remote {
    inner: Mutex<Inner>,
    tunnel: Arc<Mutex<Tunnel>>,
    root: PathBuf,
    port: u16,
    /// Run the named tunnel (the real app).
    real: bool,
    quick: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantView {
    pub id: String,
    pub name: String,
    pub at: i64,
    pub used: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    pub on: bool,
    /// The 域名 (empty: none yet).
    pub host: String,
    /// Whether this build runs the named tunnel (else: local only, or a quick tunnel).
    pub tunnel: bool,
    /// The address to give Muse (empty until there is one).
    pub url: String,
    /// off · starting · on · failed
    pub state: &'static str,
    pub error: Option<String>,
    pub grants: Vec<GrantView>,
    pub asks: Vec<Ask>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `https://Mcp.Example.com/` → `mcp.example.com`; None: not a 域名.
pub fn clean_host(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_ascii_lowercase();
    let ok = !s.is_empty() && s.len() <= 253 && s.contains('.') && s.split('.').all(|p| !p.is_empty() && p.len() <= 63 && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    ok.then_some(s)
}

fn cloudflared() -> Option<&'static str> {
    CLOUDFLARED.into_iter().find(|p| std::path::Path::new(p).exists())
}

fn last_lines(out: &[u8], n: usize) -> String {
    let text = String::from_utf8_lossy(out);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

impl Remote {
    pub fn new(root: PathBuf, mode: Mode) -> Remote {
        let real = mode == Mode::Real && !cfg!(test);
        let quick = !real && std::env::var(QUICK_ENV).as_deref() == Ok("quick");
        Remote { inner: Mutex::default(), tunnel: Arc::default(), root, port: if real { REAL_PORT } else { SCRATCH_PORT }, real, quick }
    }

    fn running(&self) -> bool {
        lock(&self.inner).server.is_some()
    }

    /// Serves (and tunnels); Ok when already running.
    pub fn start(&self, app: &AppHandle) -> Result<(), String> {
        if self.running() {
            return Ok(());
        }
        let st = app.state::<AppState>();
        let (saved, host) = st.youzi.with_db(|c| Ok((store::pref_get::<Saved>(c, SAVED)?.unwrap_or_default(), store::pref_get::<String>(c, HOST)?.unwrap_or_default())))?;
        if self.real && host.is_empty() {
            return Err("先填域名".into());
        }
        let server = match tiny_http::Server::http(("127.0.0.1", self.port)) {
            Ok(s) => Arc::new(s),
            Err(e) => {
                let e = format!("端口 {} 开不了：{e}", self.port);
                lock(&self.inner).error = Some(e.clone());
                return Err(e);
            }
        };
        let http = Arc::new(Mutex::new(Http::new(self.root.clone(), Auth::new(saved, false))));
        let thread = {
            let (server, http, app) = (server.clone(), http.clone(), app.clone());
            std::thread::spawn(move || serve(&server, &http, &app))
        };
        let run = {
            let mut g = lock(&self.inner);
            g.run += 1;
            g.server = Some(server);
            g.thread = Some(thread);
            g.http = Some(http);
            g.error = None;
            g.run
        };
        if self.real || self.quick {
            *lock(&self.tunnel) = Tunnel { starting: true, ..Tunnel::default() };
            let (tunnel, root, port, real) = (self.tunnel.clone(), self.root.clone(), self.port, self.real);
            let app = app.clone();
            std::thread::spawn(move || {
                let started = run_tunnel(&tunnel, &root, port, if real { Some(host.as_str()) } else { None });
                // stopped meanwhile: this tunnel belongs to no one
                let stale = app.state::<Remote>().inner.lock().map_or(true, |g| g.run != run || g.server.is_none());
                if let Err(e) = started {
                    let mut t = lock(&tunnel);
                    t.starting = false;
                    t.error = Some(e);
                } else if stale {
                    stop_tunnel(&tunnel, &root);
                }
            });
        }
        Ok(())
    }

    pub fn stop(&self) {
        let (server, thread) = {
            let mut g = lock(&self.inner);
            g.http = None;
            g.error = None;
            (g.server.take(), g.thread.take())
        };
        if let Some(s) = server {
            s.unblock();
        }
        if let Some(t) = thread {
            let _ = t.join();
        }
        stop_tunnel(&self.tunnel, &self.root);
    }

    fn http(&self) -> Option<Arc<Mutex<Http>>> {
        lock(&self.inner).http.clone()
    }

    pub fn view(&self, on: bool, host: String, saved: Saved) -> RemoteView {
        let (grants, asks) = match self.http() {
            Some(h) => {
                let mut h = lock(&h);
                (h.auth.grants(), h.auth.asks())
            }
            None => (saved.grants, vec![]),
        };
        let grants = grants.into_iter().map(|g| GrantView { id: g.id, name: g.name, at: g.at, used: g.used }).collect();
        let error = lock(&self.inner).error.clone();
        let local = format!("http://127.0.0.1:{}/mcp", self.port);
        let (state, url, error) = if !self.running() {
            (if on && error.is_some() { "failed" } else { "off" }, String::new(), error)
        } else if self.real || self.quick {
            let mut t = lock(&self.tunnel);
            reap(&mut t);
            let url = if self.real { format!("https://{host}/mcp") } else { t.quick_url.as_ref().map(|u| format!("{u}/mcp")).unwrap_or_default() };
            let state = if t.connected { "on" } else if t.starting { "starting" } else { "failed" };
            (state, url, t.error.clone())
        } else {
            ("on", local, None)
        };
        RemoteView { on, host, tunnel: self.real, url, state, error, grants, asks }
    }
}

/// The server thread: requests one at a time; the sign-in's changes kept, its asks shown.
fn serve(server: &tiny_http::Server, http: &Mutex<Http>, app: &AppHandle) {
    for mut raw in server.incoming_requests() {
        let Some(req) = http::read(&mut raw) else {
            http::respond(raw, http::Reply { status: 413, body: None, content_type: "application/json", headers: vec![], asked: String::new() });
            continue;
        };
        let (reply, saved, raised) = {
            let mut h = lock(http);
            let reply = h.route(&req);
            (reply, h.auth.take_dirty(), h.auth.take_raised())
        };
        http::respond(raw, reply);
        if let Some(saved) = saved {
            if let Err(e) = app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, SAVED, &saved)) {
                eprintln!("[mcp] 登录没存上：{e}");
            }
        }
        if !raised.is_empty() {
            crate::tray::show_main(app);
            let _ = app.emit(EVENT, &raised);
        }
    }
}

/// Forgets a cloudflared that has ended (its last lines become the error).
fn reap(t: &mut Tunnel) {
    if let Some(c) = t.child.as_mut() {
        if let Ok(Some(_)) = c.try_wait() {
            t.child = None;
            t.connected = false;
            t.starting = false;
            let tail: Vec<&str> = t.tail.iter().map(String::as_str).collect();
            t.error = Some(format!("隧道停了\n{}", tail[tail.len().saturating_sub(4)..].join("\n")));
        }
    }
}

/// A cloudflared from a Pomelo that died (its pid file), stopped.
fn stop_leftover(root: &std::path::Path) {
    let file = root.join(PID_FILE);
    let Some(pid) = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse::<u32>().ok()) else { return };
    let comm = Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if comm.ends_with("cloudflared") {
        let _ = Command::new("/bin/kill").arg(pid.to_string()).status();
    }
    let _ = std::fs::remove_file(file);
}

fn stop_tunnel(tunnel: &Mutex<Tunnel>, root: &std::path::Path) {
    let child = {
        let mut t = lock(tunnel);
        let c = t.child.take();
        *t = Tunnel::default();
        c
    };
    if let Some(mut c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_file(root.join(PID_FILE));
}

/// Makes (if missing) and routes the named tunnel to `host`, then runs it; `host` None: a quick tunnel.
fn run_tunnel(tunnel: &Arc<Mutex<Tunnel>>, root: &std::path::Path, port: u16, host: Option<&str>) -> Result<(), String> {
    let bin = cloudflared().ok_or("没装 cloudflared")?;
    stop_leftover(root);
    let quiet = |args: &[&str]| Command::new(bin).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string());
    let url = format!("http://127.0.0.1:{port}");
    let mut cmd = Command::new(bin);
    match host {
        Some(host) => {
            if !quiet(&["tunnel", "info", TUNNEL])?.status.success() {
                let o = quiet(&["tunnel", "create", TUNNEL])?;
                if !o.status.success() {
                    return Err(format!("隧道建不了（先在终端里 cloudflared tunnel login）\n{}", last_lines(&o.stderr, 3)));
                }
            }
            let o = quiet(&["tunnel", "route", "dns", "--overwrite-dns", TUNNEL, host])?;
            if !o.status.success() {
                return Err(format!("域名接不上\n{}", last_lines(&o.stderr, 3)));
            }
            cmd.args(["tunnel", "--no-autoupdate", "run", "--url", &url, TUNNEL]);
        }
        None => {
            cmd.args(["tunnel", "--no-autoupdate", "--url", &url]);
        }
    }
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cloudflared 起不来：{e}"))?;
    let _ = std::fs::write(root.join(PID_FILE), child.id().to_string());
    let err = child.stderr.take();
    lock(tunnel).child = Some(child);
    if let Some(err) = err {
        let tunnel = tunnel.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let mut t = lock(&tunnel);
                if line.contains("Registered tunnel connection") {
                    t.connected = true;
                    t.starting = false;
                    t.error = None;
                }
                if t.quick_url.is_none() {
                    if let Some(u) = line.split_whitespace().find(|w| w.starts_with("https://") && w.ends_with(".trycloudflare.com")) {
                        t.quick_url = Some(u.to_string());
                    }
                }
                t.tail.push_back(line);
                if t.tail.len() > 20 {
                    t.tail.pop_front();
                }
            }
        });
    }
    Ok(())
}

// ---------- commands ----------

/// For `youzi_mcp`: the prefs, then the view (one lock at a time).
pub fn view(app: &AppHandle) -> Result<RemoteView, String> {
    let (on, host, saved) = app.state::<AppState>().youzi.with_db(|c| {
        Ok((super::switch(c, super::REMOTE), store::pref_get::<String>(c, HOST)?.unwrap_or_default(), store::pref_get::<Saved>(c, SAVED)?.unwrap_or_default()))
    })?;
    Ok(app.state::<Remote>().view(on, host, saved))
}

/// At launch: serve if Muse's switch is on.
pub fn start_if_on(app: &AppHandle) {
    let on = app.state::<AppState>().youzi.with_db(|c| Ok(super::switch(c, super::REMOTE))).unwrap_or(false);
    if on {
        if let Err(e) = app.state::<Remote>().start(app) {
            eprintln!("[mcp] Muse 没开起来：{e}");
        }
    }
}

/// Muse's switch (a setting: no undo).
#[tauri::command]
pub async fn youzi_mcp_remote_set(app: AppHandle, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let remote = app.state::<Remote>();
        if on {
            remote.start(&app)?;
        } else {
            remote.stop();
        }
        app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, super::REMOTE, &on))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The 域名; a running tunnel moves to it.
#[tauri::command]
pub async fn youzi_mcp_remote_host(app: AppHandle, host: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = if host.trim().is_empty() { String::new() } else { clean_host(&host).ok_or("不是域名")? };
        app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, HOST, &host))?;
        let remote = app.state::<Remote>();
        if remote.running() {
            remote.stop();
            if !host.is_empty() || !remote.real {
                remote.start(&app)?;
            } else {
                app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, super::REMOTE, &false))?;
            }
        }
        Ok(host)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn youzi_mcp_asks(remote: tauri::State<Remote>) -> Vec<Ask> {
    remote.http().map(|h| lock(&h).auth.asks()).unwrap_or_default()
}

/// 允许 / 拒绝 a sign-in.
#[tauri::command]
pub fn youzi_mcp_answer(remote: tauri::State<Remote>, id: String, allow: bool) -> Result<(), String> {
    let h = remote.http().ok_or("Muse 没开")?;
    let answered = lock(&h).auth.answer(&id, allow);
    if answered {
        Ok(())
    } else {
        Err("过期了".into())
    }
}

/// 断开 one sign-in (a setting: no undo).
#[tauri::command]
pub fn youzi_mcp_revoke(app: AppHandle, id: String) -> Result<(), String> {
    let saved = match app.state::<Remote>().http() {
        Some(h) => {
            let mut h = lock(&h);
            h.auth.revoke(&id);
            h.auth.take_dirty()
        }
        None => {
            let mut saved = app.state::<AppState>().youzi.with_db(|c| store::pref_get::<Saved>(c, SAVED))?.unwrap_or_default();
            saved.grants.retain(|g| g.id != id);
            Some(saved)
        }
    };
    match saved {
        Some(s) => app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, SAVED, &s)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(clean_host(" https://MCP.Example.com/ ").as_deref(), Some("mcp.example.com"));
        assert_eq!(clean_host("mcp.example.com").as_deref(), Some("mcp.example.com"));
        for bad in ["", "localhost", "a..b", "-a.com", "a b.com", "a/b.com", "例子.com"] {
            assert!(clean_host(bad).is_none(), "{bad}");
        }
    }
}
