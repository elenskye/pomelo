//! Muse over HTTP, served by Pomelo itself (2.1 P5, requirements「MCP」): with Muse's switch on (youzi.db
//! `mcp::REMOTE`, off by default) Pomelo serves `http.rs` (behind `oauth.rs`) on 127.0.0.1 and, in the real app, runs a
//! Cloudflare named tunnel to it at the 域名 set in the 手册 (`HOST`). Off, or Pomelo quitting, stops both.
//! - The named tunnel only in the installed app on its own data folder (`named_tunnel`: not the dev build, not a
//!   `POMELO_DATA_DIR`, whatever `POMELO_REAL_MODELS` says). Those serve on another port and run no tunnel, unless
//!   `POMELO_MCP_TUNNEL=quick` (a scratch run trying Muse: a temporary trycloudflare.com address, no login needed).
//! - The tunnel is `cloudflared` (Homebrew's), named `TUNNEL`, under the login `cloudflared tunnel login` left in
//!   ~/.cloudflared: on each start it is made if missing and its DNS route set to the 域名 (never over a record that
//!   is there: no `--overwrite-dns`; the 域名 must be a subdomain, not www), then
//!   `cloudflared tunnel run --url http://127.0.0.1:<port> pomelo`. "on" once cloudflared says a connection is registered.
//!   A cloudflared left by a Pomelo that died is stopped at launch (its pid in `<data dir>/mcp-tunnel.pid`).
//! - The tunnel keeps itself up (`keep_tunnel`, one thread per start): a setup that fails (Pomelo opened at login
//!   before the network was there; Cloudflare's API unreachable) or a cloudflared that ends is tried again, after
//!   `RETRY_FIRST` seconds doubling to `RETRY_MAX`, until the switch goes off. The tunnel is only made when cloudflared
//!   says it has none of that name, never because a check failed.
//! - First time on (and when more modules are given than the 站主 saw then): the modules 「发给 MCP」 gives are listed
//!   for one confirm (`CONFIRMED`, the ones seen); the rules are the local Agents' too.
//! - Sign-ins: only in the window 连接 opens (`youzi_mcp_pair`, oauth.rs); `允许` is asked in Pomelo's window (event
//!   `mcp-ask`, the window brought forward; `youzi_mcp_answer`) with the pairing code. Clients and grants are kept in
//!   youzi.db (`SAVED`; a setting: no undo), written in ticket order (`Saver`, so 断开 is never undone by an older
//!   snapshot); 断开 is `youzi_mcp_revoke`. Turning Muse off keeps the grants (on again, Muse reads again).
//! - Each request on its own short thread (at most `WORKERS`, else 503): a slow one holds up no other, nor Pomelo.
//! - Muse's writes (write.rs) go through `InApp`: one undo step each, the window told to read again (as after 速记小窗).
//!   Stopping shuts the desk: nothing more is written, no delete's code is left.
//! - Locks, in this order only: `saver` → youzi.db; `inner` / an `Auth` are let go before either.

use super::http::{self, lock, Guard, Http, Reply};
use super::oauth::{self, Ask, Auth, Saved, Saver};
use super::write::{Desk, Writer};
use crate::youzi::data::CloudSetting;
use crate::youzi::{store, Mode};
use crate::AppState;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// youzi.db pref: the 域名 the tunnel answers at (`mcp.example.com`).
pub const HOST: &str = "mcp.remote.host";
/// youzi.db pref: the sign-in's clients and grants (`oauth::Saved`).
pub const SAVED: &str = "mcp.remote.auth";
/// youzi.db pref: the modules the 站主 saw given when turning Muse on (`[key]`).
pub const CONFIRMED: &str = "mcp.remote.confirmed";
pub const EVENT: &str = "mcp-ask";
const TUNNEL: &str = "pomelo";
const REAL_PORT: u16 = 8765;
const SCRATCH_PORT: u16 = 8766;
const PID_FILE: &str = "mcp-tunnel.pid";
const CLOUDFLARED: [&str; 2] = ["/opt/homebrew/bin/cloudflared", "/usr/local/bin/cloudflared"];
const QUICK_ENV: &str = "POMELO_MCP_TUNNEL";
/// Requests served at once.
const WORKERS: usize = 8;
/// Seconds before a failed tunnel is tried again: the first wait, doubling up to the longest.
const RETRY_FIRST: u64 = 5;
const RETRY_MAX: u64 = 300;

/// Muse's writes in the app.
struct InApp(AppHandle);

impl Writer for InApp {
    fn write(&self, f: &mut dyn FnMut(&Connection) -> Result<String, String>) -> Result<(), String> {
        undoable(&self.0.state::<AppState>(), f)?;
        // the lock is let go by now; App.tsx reads everything again
        let _ = self.0.emit_to("main", "capture-saved", ());
        Ok(())
    }
}

/// One write as one undo step, named by what `f` says it did.
pub(super) fn undoable(state: &AppState, f: &mut dyn FnMut(&Connection) -> Result<String, String>) -> Result<(), String> {
    state.with_undo_steps(|c, steps| {
        let (label, change) = crate::undo::record(c, |c| f(c))?;
        if let Some(change) = change {
            steps.push((label, change));
        }
        Ok(())
    })
}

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
    http: Option<Arc<Http>>,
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
    saver: Mutex<Saver>,
    workers: Arc<AtomicUsize>,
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
    /// The 连接 window's seconds left (0: shut).
    pub pair: u64,
}

/// `https://Mcp.Example.com/` → `mcp.example.com`; None: not a subdomain one could give the tunnel (an apex or `www`
/// would take the website's record).
pub fn clean_host(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_ascii_lowercase();
    let labels: Vec<&str> = s.split('.').collect();
    let label = |p: &&str| !p.is_empty() && p.len() <= 63 && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let tld = labels.last().is_some_and(|t| t.len() >= 2 && t.bytes().all(|b| b.is_ascii_alphabetic()));
    let ok = s.len() <= 253 && labels.len() >= 3 && labels[0] != "www" && labels.iter().all(label) && tld;
    ok.then_some(s)
}

/// The named tunnel (the real 域名, the real data): only the installed app on its own folder.
pub fn named_tunnel(mode: Mode, debug_build: bool, scratch_dir: bool) -> bool {
    mode == Mode::Real && !debug_build && !scratch_dir
}

/// Turning Muse on asks first: never confirmed, or a module given now that wasn't then.
pub fn needs_confirm(given: &[CloudSetting], seen: Option<&[String]>) -> bool {
    match seen {
        None => true,
        Some(seen) => given.iter().any(|g| !seen.contains(&g.module)),
    }
}

fn cloudflared() -> Option<&'static str> {
    CLOUDFLARED.into_iter().find(|p| std::path::Path::new(p).exists())
}

fn last_lines(out: &[u8], n: usize) -> String {
    let text = String::from_utf8_lossy(out);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !l.contains("is outdated")).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

impl Remote {
    /// `scratch_dir`: POMELO_DATA_DIR is set.
    pub fn new(root: PathBuf, mode: Mode, scratch_dir: bool) -> Remote {
        let real = !cfg!(test) && named_tunnel(mode, cfg!(debug_assertions), scratch_dir);
        let quick = !real && std::env::var(QUICK_ENV).as_deref() == Ok("quick");
        Remote { inner: Mutex::default(), tunnel: Arc::default(), root, port: if real { REAL_PORT } else { SCRATCH_PORT }, real, quick, saver: Mutex::default(), workers: Arc::default() }
    }

    fn running(&self) -> bool {
        lock(&self.inner).server.is_some()
    }

    fn auth(&self) -> Option<Arc<Mutex<Auth>>> {
        lock(&self.inner).http.as_ref().map(|h| h.auth.clone())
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
        let guard = Guard::new(self.real.then_some(host.as_str()), self.port, self.quick);
        let http = Arc::new(Http::new(self.root.clone(), Auth::new(saved, false), guard, Desk::new(InApp(app.clone()))));
        let thread = {
            let (server, http, app, workers) = (server.clone(), http.clone(), app.clone(), self.workers.clone());
            std::thread::spawn(move || serve(&server, &http, &app, &workers))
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
                // stopped (or started again) meanwhile: this tunnel belongs to no one
                let alive = || app.state::<Remote>().inner.lock().is_ok_and(|g| g.run == run && g.server.is_some());
                keep_tunnel(&tunnel, &root, port, if real { Some(host.as_str()) } else { None }, &alive);
            });
        }
        Ok(())
    }

    pub fn stop(&self) {
        let (server, thread, http) = {
            let mut g = lock(&self.inner);
            g.error = None;
            (g.server.take(), g.thread.take(), g.http.take())
        };
        // a request still running keeps and writes nothing more
        if let Some(h) = http {
            h.desk.shut();
            lock(&h.auth).close();
        }
        if let Some(s) = server {
            s.unblock();
        }
        if let Some(t) = thread {
            let _ = t.join();
        }
        stop_tunnel(&self.tunnel, &self.root);
    }

    /// Keeps a snapshot unless a newer one was written.
    fn save(&self, app: &AppHandle, ticket: u64, saved: &Saved) -> Result<(), String> {
        let mut saver = lock(&self.saver);
        if !saver.take(ticket) {
            return Ok(());
        }
        app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, SAVED, saved))
    }

    /// Changes what is kept while nothing serves (a fresh ticket: newer than any snapshot).
    fn save_with(&self, app: &AppHandle, change: impl FnOnce(&mut Saved)) -> Result<(), String> {
        let mut saver = lock(&self.saver);
        saver.take(oauth::ticket());
        app.state::<AppState>().youzi.with_db(|c| {
            let mut saved = store::pref_get::<Saved>(c, SAVED)?.unwrap_or_default();
            change(&mut saved);
            store::pref_set(c, SAVED, &saved)
        })
    }

    pub fn view(&self, on: bool, host: String, saved: Saved) -> RemoteView {
        let (grants, asks, pair) = match self.auth() {
            Some(a) => {
                let mut a = lock(&a);
                (a.grants(), a.asks(), a.window_left())
            }
            None => (saved.grants, vec![], 0),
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
        RemoteView { on, host, tunnel: self.real, url, state, error, grants, asks, pair }
    }
}

/// Frees a worker's place when its thread ends (a panic too).
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The server thread: each request on its own thread; past `WORKERS` at once, 503.
fn serve(server: &tiny_http::Server, http: &Arc<Http>, app: &AppHandle, workers: &Arc<AtomicUsize>) {
    for raw in server.incoming_requests() {
        if workers.fetch_add(1, Ordering::SeqCst) >= WORKERS {
            workers.fetch_sub(1, Ordering::SeqCst);
            http::respond(raw, Reply::plain(503));
            continue;
        }
        let slot = Slot(workers.clone());
        let (http, app) = (http.clone(), app.clone());
        std::thread::spawn(move || {
            let _slot = slot;
            handle(raw, &http, &app);
        });
    }
}

/// One request: answered, the sign-in's changes kept, its asks shown.
fn handle(mut raw: tiny_http::Request, http: &Http, app: &AppHandle) {
    let Some(req) = http::read(&mut raw) else {
        http::respond(raw, Reply::plain(413));
        return;
    };
    let reply = http.route(&req);
    http::respond(raw, reply);
    let (saved, raised) = {
        let mut a = lock(&http.auth);
        (a.take_dirty(), a.take_raised())
    };
    if let Some((ticket, saved)) = saved {
        if let Err(e) = app.state::<Remote>().save(app, ticket, &saved) {
            eprintln!("[mcp] 登录没存上：{e}");
        }
    }
    if !raised.is_empty() {
        crate::tray::show_main(app);
        let _ = app.emit(EVENT, &raised);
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

/// What a failed cloudflared command means, from its stderr: no network (tried again soon), no login, or its own words.
fn explain(what: &str, stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines = last_lines(stderr, 3);
    if offline(&text) {
        format!("连不上 Cloudflare\n{lines}")
    } else if text.contains("cert.pem") || text.contains("origin cert") {
        format!("{what}（先在终端里 cloudflared tunnel login）\n{lines}")
    } else {
        format!("{what}\n{lines}")
    }
}

/// cloudflared couldn't reach the network (DNS, the connection), as opposed to being told no.
fn offline(stderr: &str) -> bool {
    ["no such host", "dial tcp", "i/o timeout", "network is unreachable", "connection refused", "connection reset", "TLS handshake", "deadline exceeded"].iter().any(|m| stderr.contains(m))
}

/// The wait after `last` seconds (0: the first failure).
fn retry_after(last: u64) -> u64 {
    if last == 0 { RETRY_FIRST } else { (last * 2).min(RETRY_MAX) }
}

/// Keeps the tunnel up while `alive`: sets it up and runs it, and after a failure or cloudflared ending waits and tries
/// again (the error shows meanwhile). A tunnel that connected starts the waits over.
fn keep_tunnel(tunnel: &Arc<Mutex<Tunnel>>, root: &std::path::Path, port: u16, host: Option<&str>, alive: &dyn Fn() -> bool) {
    let mut wait = 0;
    loop {
        match run_tunnel(tunnel, root, port, host, alive) {
            Ok(()) => {
                // until cloudflared ends (or the switch goes off)
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    if !alive() {
                        return;
                    }
                    let mut t = lock(tunnel);
                    if t.connected {
                        wait = 0;
                    }
                    reap(&mut t);
                    if t.child.is_none() {
                        break;
                    }
                }
            }
            Err(e) => {
                if !alive() {
                    return;
                }
                let mut t = lock(tunnel);
                t.starting = false;
                t.error = Some(e);
            }
        }
        wait = retry_after(wait);
        for _ in 0..wait {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if !alive() {
                return;
            }
        }
        let mut t = lock(tunnel);
        t.starting = true;
        t.connected = false;
    }
}

/// Makes (if cloudflared says there is none) and routes the named tunnel to `host` (never over an existing record),
/// then runs it; `host` None: a quick tunnel. Not `alive` any more once cloudflared is up: it is stopped, not kept.
fn run_tunnel(tunnel: &Arc<Mutex<Tunnel>>, root: &std::path::Path, port: u16, host: Option<&str>, alive: &dyn Fn() -> bool) -> Result<(), String> {
    let bin = cloudflared().ok_or("没装 cloudflared")?;
    stop_leftover(root);
    let quiet = |args: &[&str]| Command::new(bin).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string());
    let url = format!("http://127.0.0.1:{port}");
    let mut cmd = Command::new(bin);
    match host {
        Some(host) => {
            let o = quiet(&["tunnel", "info", TUNNEL])?;
            if !o.status.success() {
                if !String::from_utf8_lossy(&o.stderr).contains("neither the ID nor the name") {
                    return Err(explain("隧道查不了", &o.stderr));
                }
                let o = quiet(&["tunnel", "create", TUNNEL])?;
                if !o.status.success() {
                    return Err(explain("隧道建不了", &o.stderr));
                }
            }
            let o = quiet(&["tunnel", "route", "dns", TUNNEL, host])?;
            if !o.status.success() {
                return Err(explain("域名接不上", &o.stderr));
            }
            cmd.args(["tunnel", "--no-autoupdate", "run", "--url", &url, TUNNEL]);
        }
        None => {
            cmd.args(["tunnel", "--no-autoupdate", "--url", &url]);
        }
    }
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cloudflared 起不来：{e}"))?;
    if !alive() {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(());
    }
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

/// At launch: a cloudflared a Pomelo that died left running stopped (the real app), then serve if Muse's switch is on.
pub fn start_if_on(app: &AppHandle) {
    let remote = app.state::<Remote>();
    if remote.real {
        stop_leftover(&remote.root);
    }
    let on = app.state::<AppState>().youzi.with_db(|c| Ok(super::switch(c, super::REMOTE))).unwrap_or(false);
    if on {
        if let Err(e) = remote.start(app) {
            eprintln!("[mcp] 云端 MCP 没开起来：{e}");
        }
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Muse's switch (a setting: no undo). Turning it on the first time (or with more modules given than then): the
/// modules it would give come back to confirm, nothing started; `confirmed` again starts it.
#[tauri::command]
pub async fn youzi_mcp_remote_set(app: AppHandle, on: bool, confirmed: Option<bool>) -> Result<Option<Vec<CloudSetting>>, String> {
    blocking(move || {
        let remote = app.state::<Remote>();
        let st = app.state::<AppState>();
        if on {
            let given: Vec<CloudSetting> = super::shown_rules(&st)?.into_iter().filter(|r| r.allowed).collect();
            let seen = st.youzi.with_db(|c| store::pref_get::<Vec<String>>(c, CONFIRMED))?;
            if confirmed != Some(true) && needs_confirm(&given, seen.as_deref()) {
                return Ok(Some(given));
            }
            if confirmed == Some(true) {
                let mut seen = seen.unwrap_or_default();
                seen.extend(given.into_iter().map(|g| g.module).filter(|m| !seen.contains(m)).collect::<Vec<_>>());
                st.youzi.with_db(|c| store::pref_set(c, CONFIRMED, &seen))?;
            }
            remote.start(&app)?;
        } else {
            remote.stop();
        }
        st.youzi.with_db(|c| store::pref_set(c, super::REMOTE, &on))?;
        Ok(None)
    })
    .await
}

/// The 域名; a running tunnel moves to it.
#[tauri::command]
pub async fn youzi_mcp_remote_host(app: AppHandle, host: String) -> Result<String, String> {
    blocking(move || {
        let host = if host.trim().is_empty() { String::new() } else { clean_host(&host).ok_or("要子域名")? };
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
}

/// 连接: the window for one sign-in opens; its seconds.
#[tauri::command]
pub async fn youzi_mcp_pair(app: AppHandle) -> Result<u64, String> {
    blocking(move || {
        let auth = app.state::<Remote>().auth().ok_or("云端 MCP 没开")?;
        let secs = lock(&auth).open();
        Ok(secs)
    })
    .await
}

#[tauri::command]
pub async fn youzi_mcp_asks(app: AppHandle) -> Result<Vec<Ask>, String> {
    blocking(move || Ok(app.state::<Remote>().auth().map(|a| lock(&a).asks()).unwrap_or_default())).await
}

/// 允许 / 拒绝 a sign-in.
#[tauri::command]
pub async fn youzi_mcp_answer(app: AppHandle, id: String, allow: bool) -> Result<(), String> {
    blocking(move || {
        let auth = app.state::<Remote>().auth().ok_or("云端 MCP 没开")?;
        let answered = lock(&auth).answer(&id, allow);
        answered.then_some(()).ok_or_else(|| "过期了".into())
    })
    .await
}

/// 断开 one sign-in (a setting: no undo).
#[tauri::command]
pub async fn youzi_mcp_revoke(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || {
        let remote = app.state::<Remote>();
        match remote.auth() {
            Some(a) => {
                if let Some(h) = &lock(&remote.inner).http {
                    h.desk.revoke(&id);
                }
                let snapshot = {
                    let mut a = lock(&a);
                    a.revoke(&id);
                    a.take_dirty()
                };
                match snapshot {
                    Some((ticket, saved)) => remote.save(&app, ticket, &saved),
                    None => Ok(()),
                }
            }
            None => remote.save_with(&app, |saved| saved.grants.retain(|g| g.id != id)),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(clean_host(" https://MCP.Example.com/ ").as_deref(), Some("mcp.example.com"));
        assert_eq!(clean_host("mcp.example.com").as_deref(), Some("mcp.example.com"));
        assert_eq!(clean_host("a.b.example.co").as_deref(), Some("a.b.example.co"));
        // the website's own records: the apex, www
        for bad in ["", "localhost", "example.com", "www.example.com", "WWW.example.com", "a..b.com", "-a.b.com", "a b.c.com", "a/b.c.com", "例子.c.com", "mcp.example.c0m", "mcp.example.c"] {
            assert!(clean_host(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_named_tunnel_only_in_the_installed_app_on_its_own_data() {
        assert!(named_tunnel(Mode::Real, false, false));
        // POMELO_REAL_MODELS=1 makes the dev build or a scratch folder Real: still no tunnel
        assert!(!named_tunnel(Mode::Real, true, false));
        assert!(!named_tunnel(Mode::Real, false, true));
        assert!(!named_tunnel(Mode::Mock, false, false));
        // and never in tests
        assert!(!Remote::new(PathBuf::from("/nowhere"), Mode::Real, false).real);
    }

    #[test]
    fn a_failed_tunnel_says_why_and_waits_longer_each_time() {
        // Pomelo opened at login before the network was there (12-12)
        let dns = b"failed to create tunnel: Create Tunnel API call failed: REST request failed: Post \"https://api.cloudflare.com/client/v4/accounts/x/cfd_tunnel\": dial tcp: lookup api.cloudflare.com: no such host";
        assert!(explain("隧道查不了", dns).starts_with("连不上 Cloudflare\n"));
        assert!(explain("隧道查不了", b"Cannot determine default origin certificate path. No file cert.pem in [~/.cloudflared]").starts_with("隧道查不了（先在终端里 cloudflared tunnel login）"));
        // cloudflared's version nag is not the reason
        assert_eq!(explain("域名接不上", b"An A, AAAA, or CNAME record with that host already exists.\n2026-12-12T04:51:43Z WRN Your version 2026.10.7 is outdated. We recommend upgrading it to 2026.12.0"), "域名接不上\nAn A, AAAA, or CNAME record with that host already exists.");
        assert!(!offline("error parsing tunnel ID: pomelo is neither the ID nor the name of any of your tunnels"));
        let mut waits = vec![];
        let mut w = 0;
        for _ in 0..8 {
            w = retry_after(w);
            waits.push(w);
        }
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 300, 300]);
    }

    #[test]
    fn asks_before_giving_more_than_was_seen() {
        let g = |m: &str| CloudSetting { module: m.into(), label: m.into(), allowed: true };
        assert!(needs_confirm(&[], None), "the first time, even nothing given");
        assert!(needs_confirm(&[g("todo")], None));
        let seen = vec!["todo".to_string(), "books".to_string()];
        assert!(!needs_confirm(&[g("todo")], Some(&seen)), "fewer: no");
        assert!(!needs_confirm(&[g("todo"), g("books")], Some(&seen)));
        assert!(needs_confirm(&[g("todo"), g("notes")], Some(&seen)), "a new one: again");
    }
}
