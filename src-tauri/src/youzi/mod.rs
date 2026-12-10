//! 柚子 (v0.3): Pomelo's LLM service.
//! Rules (requirements.md「柚子」):
//! - Data: youzi.db (store.rs), never pomelo.db. Only Rust reads/writes it.
//! - Models: local models via ~/Documents/LLM/scripts/llmctl.sh and config/models.json
//!   (runtime.rs, catalog.rs): chat one at a time on 8080, the embedding (8081) and rerank (8082)
//!   services Pomelo starts on demand and stops when idle; and six cloud services (cloud.rs,
//!   provider.rs). Pomelo never modifies the LLM folder.
//! - Mode: `Real` only for the installed app on the real data dir (or POMELO_REAL_MODELS=1);
//!   dev builds, tests and scratch data dirs are `Mock`: built-in catalog, simulated operations,
//!   canned replies, keys in memory — no script, no network, no keychain.
//! - Model control, cloud keys and 芝麻开门 are never AI tools.
//! - Every call goes through a 模型预设 (profiles.rs). 柚子现在选的 (`profile:<id>`, preference `model.selection`) is
//!   shared by the page and the menu bar; a reply being written keeps the one it started with. A route (`Route`) is
//!   made of a profile: its model, window, reply cap, 思考 and 思考强度 (`level`), and what the bill needs.

pub mod act;
pub mod ask;
pub mod atlas;
pub mod bill;
pub mod made;
pub mod assist;
pub mod assistants;
pub mod brief;
pub mod catalog;
pub mod chat;
pub mod cite;
pub mod cloud;
pub mod data;
pub mod delegate;
pub mod context;
pub mod embed;
pub mod export;
pub mod files;
pub mod fileundo;
pub mod find;
pub mod index;
pub mod knowledge;
pub mod library;
pub mod talk;
pub mod tidy;
pub mod recall;
pub mod memory;
pub mod office;
pub mod own;
pub mod pdf;
pub mod profiles;
pub mod provider;
pub mod reading;
pub mod rerank;
pub mod scans;
pub mod schedule;
pub mod handbook;
pub mod prompts;
pub mod skills;
pub mod tools;
pub mod runtime;
pub mod storage;
pub mod store;
pub mod templates;
pub mod transfer;
pub mod drafts;
pub mod word;
pub mod work;
pub mod yearly;

use crate::backup;
use crate::paths::DataPaths;
use crate::AppState;
use cloud::{CloudModel, KeyStore, Service};
use profiles::Profile;
use provider::Target;
use rusqlite::Connection;
use runtime::{Action, IssueKind, LocalStatus, Runtime, ServiceStatus, Svc};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

pub const REAL_ENV: &str = "POMELO_REAL_MODELS";
const SELECTION_KEY: &str = "model.selection";
/// The embedding / rerank model chosen in settings (a manifest key).
fn service_key(svc: Svc) -> String {
    format!("model.{}", svc.arg())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Real,
    Mock,
}

/// `data_dir_overridden`: POMELO_DATA_DIR is set (scratch runs of a release build).
pub fn mode(data_dir_overridden: bool) -> Mode {
    if cfg!(test) {
        return Mode::Mock;
    }
    if std::env::var(REAL_ENV).as_deref() == Ok("1") {
        return Mode::Real;
    }
    if cfg!(debug_assertions) || data_dir_overridden {
        Mode::Mock
    } else {
        Mode::Real
    }
}

pub struct Youzi {
    pub mode: Mode,
    conn: Mutex<Option<Connection>>,
    error: Option<String>,
    db_path: PathBuf,
    files_dir: PathBuf,
    pub runtime: Runtime,
    pub keys: KeyStore,
    pub runs: chat::Runs,
    /// 知识库 scans and builds (knowledge.rs).
    pub kb: knowledge::Jobs,
    /// 知识库 PDFs' pages recognized on this Mac, in the background (scans.rs; ocr.db).
    pub scans: scans::Scans,
    /// 助手 at work (assistants/).
    pub assistants: assistants::State,
    /// 委派 running (delegate.rs).
    pub delegations: delegate::Live,
    app: OnceLock<AppHandle>,
}

impl Youzi {
    /// Opens youzi.db (a failure only disables 柚子; the rest of Pomelo keeps working).
    pub fn init(paths: &DataPaths, home: &Path, mode: Mode) -> Self {
        let opened = store::adopt_old_names(paths).and_then(|_| {
            let existed = paths.youzi_db.exists();
            store::open(&paths.youzi_db, &paths.backups).inspect(|c| {
                if existed {
                    if let Err(e) = backup::daily_of(backup::Store::Youzi, c, &paths.backups) {
                        eprintln!("youzi daily backup failed: {e}");
                    }
                }
            })
        });
        let (conn, error) = match opened {
            Ok(c) => (Some(c), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(c) = conn.as_ref() {
            bill::load(c);
            if let Err(e) = storage::sweep_after_upgrade(c, &paths.youzi_files) {
                eprintln!("youzi sweep after upgrade failed: {e}");
            }
        }
        let runtime = Runtime::new(mode, runtime::LlmPaths::new(home));
        for svc in Svc::ALL {
            runtime.choose(svc, conn.as_ref().and_then(|c| store::pref_get::<String>(c, &service_key(svc)).ok().flatten()));
        }
        Youzi {
            mode,
            conn: Mutex::new(conn),
            error,
            db_path: paths.youzi_db.clone(),
            files_dir: paths.youzi_files.clone(),
            runtime,
            keys: match mode {
                Mode::Real => KeyStore::keychain(),
                // a dev build runs on the mock services: a pretend key for each interface, so a cloud profile works as it comes
                Mode::Mock if !cfg!(test) => KeyStore::pretend(),
                Mode::Mock => KeyStore::memory(),
            },
            runs: chat::Runs::default(),
            kb: knowledge::Jobs::default(),
            scans: scans::Scans::new(&paths.root),
            assistants: assistants::State::default(),
            delegations: delegate::Live::default(),
            app: OnceLock::new(),
        }
    }

    /// Where stored copies of attachments (and the Inbox's files) live (youzi-files/).
    pub fn files_dir(&self) -> &Path {
        &self.files_dir
    }

    pub fn is_open(&self) -> bool {
        self.conn.lock().map(|c| c.is_some()).unwrap_or(false)
    }

    pub(crate) fn with_db<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T, String>) -> Result<T, String> {
        let mut guard = self.conn.lock().map_err(|_| "柚子的数据库连接异常，请重启 App".to_string())?;
        match guard.as_mut() {
            Some(c) => f(c),
            None => Err(format!("柚子的数据库没有打开：{}", self.error.as_deref().unwrap_or("未知原因"))),
        }
    }

    pub fn set_app(&self, app: AppHandle) {
        bill::sink(&app);
        let _ = self.app.set(app);
    }

    /// Something the menu bar shows changed.
    pub fn changed(&self) {
        if let Some(app) = self.app.get() {
            crate::tray::refresh(app);
        }
    }

    /// 柚子现在选的: the profile the top bar has (a deleted one: the first). None only when there are none.
    pub fn selection(&self) -> Option<Profile> {
        self.with_db(|c| {
            let all = profiles::list(c)?;
            let code: Option<String> = store::pref_get(c, SELECTION_KEY)?;
            let id = code.as_deref().and_then(profiles::id_of).map(String::from);
            Ok(id.and_then(|id| all.iter().find(|p| p.id == id).cloned()).or_else(|| all.into_iter().next()))
        })
        .ok()
        .flatten()
    }

    fn set_selection(&self, code: &str) -> Result<(), String> {
        self.with_db(|c| store::pref_set(c, SELECTION_KEY, &code))
    }

    /// The profile a choice names: `profile:<id>`; none, another code or a deleted one → 柚子现在选的.
    pub fn profile(&self, code: Option<&str>) -> Result<Profile, String> {
        let own = match code.and_then(profiles::id_of) {
            Some(id) => self.with_db(|c| profiles::get(c, id))?,
            None => None,
        };
        own.or_else(|| self.selection()).ok_or_else(|| NO_PROFILE.to_string())
    }

    pub fn status(&self) -> Status {
        let (cloud, profiles) = self.with_db(|c| Ok((cloud::models(c)?, profiles::list(c)?))).unwrap_or_default();
        Status {
            mode: self.mode,
            error: self.error.clone(),
            local: self.runtime.local_status(),
            embedding: self.runtime.service_status(Svc::Embedding),
            rerank: self.runtime.service_status(Svc::Rerank),
            selection: self.selection().map(|p| p.code()).unwrap_or_default(),
            keys: Service::ALL.iter().map(|s| KeyInfo { service: *s, name: s.name().into(), saved: self.keys.has(s.code()) }).collect(),
            cloud,
            profiles,
            generating: self.runs.busy(),
            active: self.runs.list(),
            unseen: self.with_db(|c| Ok(talk::unseen(c))).unwrap_or(0),
            bill: bill::gauge(),
        }
    }

    /// Where a new reply (or summary) goes: 柚子现在选的.
    pub fn target(&self) -> Result<Route, String> {
        self.route_for(None, true)
    }

    /// For measuring only (the context check while typing): never reads the keychain, so a cloud
    /// route carries no key and must not be sent to.
    pub fn measure_route(&self) -> Result<Route, String> {
        self.route_for(None, false)
    }

    /// Where work for a choice goes (`profile:<id>`; see `profile`). A local profile uses the local model running now
    /// (callers that may start one: schedule.rs `route`).
    pub fn route_for(&self, code: Option<&str>, with_key: bool) -> Result<Route, String> {
        let p = self.profile(code)?;
        self.route_of(&p, with_key)
    }

    pub fn route_of(&self, p: &Profile, with_key: bool) -> Result<Route, String> {
        let level = p.level();
        if p.local_key().is_some() {
            let Some((m, served)) = self.runtime.ready_model() else {
                let s = self.runtime.local_status();
                return Err(if s.working || s.readiness == runtime::Readiness::Loading { "模型还在加载，等它就绪再发送。".into() } else { "本地模型还没有运行。".into() });
            };
            let window = p.max_input.map_or(m.context, |n| n.min(m.context));
            let (target, window) = if self.mode == Mode::Mock { (Target::Mock { thinking: m.thinking, bill: None }, context::MOCK_WINDOW.min(window)) } else { (Target::Local { model: served }, window) };
            let level = if m.thinking { level } else { cloud::Level::off() };
            return Ok(Route { target, model: format!("local:{}", m.key), name: p.name.clone(), window, think: cloud::Think::local(m.thinking), level });
        }
        let id = p.cloud_id().unwrap_or_default();
        let mut m = self.with_db(|c| cloud::model(c, id))?.ok_or("这个预设用的模型已经被删除了，请在「柚子 → 手册 → 预设」里改一下。")?;
        m.context_window = p.max_input.map_or(m.context_window, |n| n.min(m.context_window));
        m.max_output_tokens = p.max_output.map_or(m.max_output_tokens, |n| n.min(m.max_output_tokens)).min(m.context_window - 1);
        m.profile = p.name.clone();
        let key = if with_key { self.keys.read(m.service.code()).map_err(|_| format!("还没有保存 {} 的 API Key（设置 → API）。", m.service.name()))? } else { String::new() };
        let window = m.context_window;
        let think = m.thinking;
        let model = format!("cloud:{}", m.id);
        let target = if self.mode == Mode::Mock { Target::Mock { thinking: think != cloud::Think::Never, bill: Some(Box::new(m)) } } else { Target::Cloud { model: m, key } };
        let window = if self.mode == Mode::Mock { context::MOCK_WINDOW.min(window) } else { window };
        Ok(Route { target, model, name: p.name.clone(), window, think, level })
    }
}

pub const NO_PROFILE: &str = "还没有模型预设，请在「柚子 → 手册 → 预设」里建一个。";

/// Where model work goes: the backend, the run's model id, the name shown in history, and the
/// window from the catalog / cloud settings (a local server's own value wins, context.rs).
#[derive(Clone)]
pub struct Route {
    pub target: Target,
    pub model: String,
    pub name: String,
    pub window: i64,
    /// What the model can do about thinking.
    pub think: cloud::Think,
    /// The profile's 思考 and 思考强度: what every call on this route asks (intermediate steps: no level).
    pub level: cloud::Level,
}

impl Route {
    /// The reply cap with room for reasoning when this work thinks.
    pub fn with_thinking(&self, max: i64, thinking: bool) -> i64 {
        if self.think.thinks(thinking) { max + context::think_room(self.window) } else { max }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub service: Service,
    pub name: String,
    pub saved: bool,
}

/// Everything the page, settings and the menu bar show about models.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub mode: Mode,
    /// youzi.db could not be opened.
    pub error: Option<String>,
    pub local: LocalStatus,
    pub embedding: ServiceStatus,
    pub rerank: ServiceStatus,
    /// 柚子现在选的: "profile:<id>" ("" when there are none).
    pub selection: String,
    /// 设置 → 模型预设: the models and the profiles made of them.
    pub cloud: Vec<CloudModel>,
    pub profiles: Vec<Profile>,
    /// This month's bill (bill.rs), for the warnings.
    pub bill: bill::Gauge,
    pub keys: Vec<KeyInfo>,
    /// Anything being written.
    pub generating: bool,
    /// What is being written, one per conversation (to show and stop it after the page reloaded).
    pub active: Vec<chat::ActiveRun>,
    /// Conversations from 定时任务 not opened yet (the dot on 柚子 in the sidebar).
    pub unseen: i64,
}

/// Polls model status (local API every 3 s, every second during an operation; the embedding and
/// rerank services every 5 s), stops the services Pomelo started once idle (checked every 30 s)
/// and keeps the menu bar current. Mock mode only refreshes the menu bar and the idle stops.
/// Every 5 minutes it also takes the day's backups if missing: Pomelo may stay hidden in the menu
/// bar for days, so launch / window focus alone can no longer be relied on. Every 30 s (first 5 s
/// after launch) it runs the 定时任务 that are due (schedule.rs), every minute it tidies the main conversation (tidy.rs), every 30 s (10 s after launch) it sends
/// what waits for an idle main conversation (talk.rs `resume`), and posts the day's 系统通知 once their time comes
/// (notify.rs), 20 s in it starts 本机识别 of the 知识库 scans (scans.rs), and every 10 minutes it compares the
/// 知识库 folders with their index (knowledge.rs).
pub fn spawn_monitor(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u64 = 0;
        loop {
            let st = app.state::<AppState>();
            if tick.is_multiple_of(3) || st.youzi.runtime.local_status().working {
                st.youzi.runtime.refresh(false).await;
            }
            if tick.is_multiple_of(5) {
                for svc in Svc::ALL {
                    st.youzi.runtime.service_refresh(svc, false).await;
                }
            }
            if tick % 30 == 29 {
                for svc in st.youzi.runtime.idle_services(std::time::Instant::now()) {
                    spawn_op(&app, move |app| async move { app.state::<AppState>().youzi.runtime.service_control(svc, "stop").await });
                }
            }
            if tick % 30 == 5 {
                tauri::async_runtime::spawn(schedule::check(app.clone()));
            }
            if tick % 60 == 40 && st.youzi.is_open() {
                tauri::async_runtime::spawn(tidy::run(app.clone()));
            }
            // what waits for an idle main conversation (a restart left its queue, a 定时 result, a 委派's conclusion)
            if tick % 30 == 10 && st.youzi.is_open() {
                tauri::async_runtime::spawn(talk::resume(app.clone()));
            }
            if tick % 30 == 15 {
                crate::notify::check(&app);
            }
            if tick == 20 && st.youzi.is_open() {
                scans::wake(&app);
            }
            // 改文件's copies for 撤销 past their 30 days (fileundo.rs): two minutes in, then every six hours
            if tick % 21600 == 120 && st.youzi.is_open() {
                let undo = fileundo::undo_dir(st.youzi.files_dir());
                let _ = st.youzi.with_db(|c| fileundo::sweep(c, &undo));
            }
            if tick % knowledge::SCAN_EVERY == knowledge::SCAN_EVERY - 1 && st.youzi.is_open() && !crate::search::indexer::quiet() {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { knowledge::scan(&app).await });
            }
            crate::tray::refresh(&app);
            if tick % 300 == 299 {
                let dir = st.paths.backups.clone();
                let _ = st.with_db(|c| backup::daily(c, &dir));
                if st.youzi.is_open() {
                    let _ = st.youzi.with_db(|c| backup::daily_of(backup::Store::Youzi, c, &dir));
                }
            }
            tick += 1;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
}

/// Runs a model operation in the background, then updates the menu bar.
fn spawn_op<F>(app: &AppHandle, op: impl FnOnce(AppHandle) -> F + Send + 'static)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        op(app.clone()).await;
        app.state::<AppState>().youzi.changed();
    });
}

const LOCAL_BUSY: &str = "本地模型正在回答，等它答完再换。";

/// "profile:<id>" makes it 柚子现在选的 (a local one starts its model when another or none is running); "local:<key>"
/// (the menu bar, 重试) starts that local model. Any time (replies being written keep theirs), except changing the
/// local model while it answers.
pub fn select(app: &AppHandle, choice: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    let p = &st.youzi;
    if let Some(id) = profiles::id_of(choice) {
        let prof = p.with_db(|c| profiles::get(c, id))?.ok_or("这个预设已经被删除了")?;
        if let Some(key) = prof.local_key() {
            activate_local(app, key)?;
        }
        p.set_selection(&prof.code())?;
    } else if let Some(key) = choice.strip_prefix("local:") {
        activate_local(app, key)?;
    } else {
        return Err(format!("不认识的预设：{choice}"));
    }
    p.changed();
    Ok(())
}

/// Starts (or switches to) local model `key`, unless it's running.
fn activate_local(app: &AppHandle, key: &str) -> Result<(), String> {
    let p = &app.state::<AppState>().youzi;
    let running = p.runtime.local_status().active.is_some_and(|m| m.key == key);
    if !running && p.runs.using("local") {
        return Err(LOCAL_BUSY.into());
    }
    let _ = p.with_db(|c| Ok(assist::remember_local(c, key)));
    if !running {
        let key = key.to_string();
        spawn_op(app, move |app| async move { app.state::<AppState>().youzi.runtime.activate(&key).await });
    }
    Ok(())
}

pub fn stop_model(app: &AppHandle) -> Result<(), String> {
    if app.state::<AppState>().youzi.runs.using("local") {
        return Err("本地模型正在回答，等它答完再停止。".into());
    }
    spawn_op(app, |app| async move { app.state::<AppState>().youzi.runtime.stop().await });
    Ok(())
}

/// Starts or stops the embedding / rerank service (from settings or the menu bar).
pub fn service(app: &AppHandle, svc: Svc, action: &str) -> Result<(), String> {
    if !["start", "stop"].contains(&action) {
        return Err(format!("不认识的操作：{action}"));
    }
    let action = action.to_string();
    spawn_op(app, move |app| async move { app.state::<AppState>().youzi.runtime.service_control(svc, &action).await });
    Ok(())
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub mode: Mode,
    pub db_path: String,
    /// Attachments (and the Inbox's files).
    pub files_dir: String,
    pub schema_version: Option<i64>,
    pub error: Option<String>,
}

#[tauri::command]
pub fn youzi_info(state: State<AppState>) -> Info {
    let p = &state.youzi;
    Info { mode: p.mode, db_path: p.db_path.display().to_string(), files_dir: p.files_dir.display().to_string(), schema_version: p.with_db(|c| crate::db::user_version(c)).ok(), error: p.error.clone() }
}

/// 柚子's own UI state (last open session, list collapsed…): `ui.*` keys in youzi.db preferences.
#[tauri::command]
pub fn youzi_ui_get(state: State<AppState>, key: String) -> Result<Option<serde_json::Value>, String> {
    ui_key(&key)?;
    state.youzi.with_db(|c| store::pref_get(c, &key))
}

#[tauri::command]
pub fn youzi_ui_set(state: State<AppState>, key: String, value: serde_json::Value) -> Result<(), String> {
    ui_key(&key)?;
    state.youzi.with_db(|c| store::pref_set(c, &key, &value))
}

fn ui_key(key: &str) -> Result<(), String> {
    if key.starts_with("ui.") && key.len() <= 64 {
        Ok(())
    } else {
        Err(format!("不能这样存设置：{key}"))
    }
}

#[tauri::command]
pub fn youzi_status(state: State<AppState>) -> Status {
    state.youzi.status()
}

#[tauri::command]
pub fn youzi_select(app: AppHandle, choice: String) -> Result<(), String> {
    select(&app, &choice)
}

#[tauri::command]
pub fn youzi_model_stop(app: AppHandle) -> Result<(), String> {
    stop_model(&app)
}

/// `Action::Refresh` (an issue's 重试): re-reads the local model's and the services' state.
pub fn youzi_refresh(app: AppHandle) {
    spawn_op(&app, |app| async move {
        let st = app.state::<AppState>();
        st.youzi.runtime.refresh(true).await;
        for svc in Svc::ALL {
            st.youzi.runtime.service_refresh(svc, true).await;
        }
    });
}

#[tauri::command]
pub fn youzi_service(app: AppHandle, service: Svc, action: String) -> Result<(), String> {
    self::service(&app, service, &action)
}

/// Chooses the embedding / rerank model (a manifest key). A running service of Pomelo's switches
/// to it; another embedding model makes the search indexer rebuild the vectors.
#[tauri::command]
pub fn youzi_service_model(app: AppHandle, service: Svc, key: String) -> Result<(), String> {
    let p = &app.state::<AppState>().youzi;
    let s = p.runtime.service_status(service);
    if !s.models.iter().any(|m| m.key == key) {
        return Err("模型清单里没有这个模型".into());
    }
    p.with_db(|c| store::pref_set(c, &service_key(service), &key))?;
    p.runtime.choose(service, Some(key.clone()));
    if s.state != runtime::ServiceState::Stopped && s.ours && s.model.is_some_and(|m| m.key != key) {
        spawn_op(&app, move |app| async move { app.state::<AppState>().youzi.runtime.service_control(service, "switch").await });
    }
    p.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_issue_action(app: AppHandle, action: Action) -> Result<(), String> {
    let p = &app.state::<AppState>().youzi;
    let open = |path: &Path| -> Result<(), String> {
        if p.mode == Mode::Mock {
            return Err("模拟模式下没有这个文件".into());
        }
        if !path.exists() {
            return Err(format!("找不到这个文件：{}", path.display()));
        }
        app.opener().open_path(path.display().to_string(), None::<&str>).map_err(|e| format!("打不开：{e}"))
    };
    match action {
        Action::RetryStart { key } => select(&app, &format!("local:{key}")),
        Action::RetryStop => stop_model(&app),
        Action::Refresh => {
            youzi_refresh(app.clone());
            Ok(())
        }
        Action::OpenServerLog => open(&p.runtime.llm.server_log),
        Action::OpenCatalog => open(&p.runtime.llm.manifest),
        Action::OpenServiceLog { service } => match p.runtime.service_log(service) {
            Some(path) => open(&path),
            None => Err("模型清单里没有这个服务的模型".into()),
        },
    }
}

#[tauri::command]
pub fn youzi_issue_dismiss(state: State<AppState>, kind: IssueKind) {
    state.youzi.runtime.dismiss(kind);
    state.youzi.changed();
}

#[tauri::command]
pub fn youzi_cloud_model_save(state: State<AppState>, model: CloudModel) -> Result<CloudModel, String> {
    let saved = state.youzi.with_db(|c| cloud::save_model(c, model))?;
    state.youzi.changed();
    Ok(saved)
}

#[tauri::command]
pub fn youzi_cloud_models_reorder(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    state.youzi.with_db(|c| cloud::reorder_models(c, &ids))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_cloud_model_delete(state: State<AppState>, id: String) -> Result<(), String> {
    let p = &state.youzi;
    if p.runs.using(&format!("cloud:{id}")) {
        return Err("这个模型正在写回复，等它写完再删除。".into());
    }
    p.with_db(|c| {
        let users = profiles::using(c, &id)?;
        if !users.is_empty() {
            return Err(format!("先删掉或改掉用它的预设：{}。", users.join("、")));
        }
        cloud::delete_model(c, &id)
    })?;
    p.changed();
    Ok(())
}

/// Saves a 模型预设 (added when its id is ""), fitted to its model.
#[tauri::command]
pub fn youzi_profile_save(state: State<AppState>, profile: Profile) -> Result<Profile, String> {
    let p = &state.youzi;
    let fits = match (profile.cloud_id(), profile.local_key()) {
        (Some(id), _) => p.with_db(|c| cloud::model(c, id))?.map(|m| profiles::Fits::cloud(&m)),
        (_, Some(key)) => p.runtime.local_status().models.into_iter().find(|m| m.key == key).map(|m| profiles::Fits::local(m.thinking, m.context)),
        _ => None,
    };
    let saved = p.with_db(|c| profiles::save(c, profile, fits.as_ref()))?;
    p.changed();
    Ok(saved)
}

#[tauri::command]
pub fn youzi_profile_delete(state: State<AppState>, id: String) -> Result<(), String> {
    state.youzi.with_db(|c| profiles::delete(c, &id))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_profiles_reorder(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    state.youzi.with_db(|c| profiles::reorder(c, &ids))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_cloud_key_save(state: State<AppState>, service: Service, key: String) -> Result<(), String> {
    state.youzi.keys.save(service.code(), &key)
}

#[tauri::command]
pub fn youzi_cloud_key_remove(state: State<AppState>, service: Service) -> Result<(), String> {
    state.youzi.keys.remove(service.code())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_are_always_mock() {
        assert_eq!(mode(false), Mode::Mock);
        assert_eq!(mode(true), Mode::Mock);
    }

    #[test]
    fn routes_follow_the_profile() {
        let dir = crate::db::tests::temp_dir("youzi-state");
        let p = Youzi::init(&DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        // 柚子现在选的: Flash Max until chosen otherwise
        assert_eq!(p.selection().unwrap().id, profiles::FIRST);
        assert!(p.target().err().unwrap().contains("还没有保存 DeepSeek 的 API Key"));
        let measured = p.measure_route().unwrap(); // measuring never needs the key
        assert_eq!((measured.model.as_str(), measured.name.as_str(), measured.level.effort().as_deref()), ("cloud:deepseek-flash", "Flash Max", Some("max")));
        p.keys.save(Service::DeepSeek.code(), "sk-test").unwrap();
        let r = p.target().unwrap();
        let Target::Mock { thinking: true, bill: Some(m) } = &r.target else { panic!("a mock route billed as its model") };
        assert_eq!((m.profile.as_str(), m.api_model.as_str()), ("Flash Max", "deepseek-flash"));
        // another profile's limits; a code that isn't a profile's (or a deleted one) → 柚子现在选的
        p.keys.save(Service::Meta.code(), "LLM_test").unwrap();
        let ember = p.route_for(Some("profile:ember"), true).unwrap();
        let Target::Mock { bill: Some(m), .. } = &ember.target else { panic!() };
        assert_eq!((m.context_window, ember.level.thinking(), ember.name.as_str()), (180_000, true, "Ember"));
        for code in [None, Some("cloud:deepseek-flash"), Some("profile:gone")] {
            assert_eq!(p.route_for(code, false).unwrap().name, "Flash Max");
        }
        // a local profile uses the model running now
        let local = p.with_db(|c| profiles::save(c, Profile { id: String::new(), name: "本地".into(), model: "local:ministral14b".into(), thinking: true, effort: None, max_input: None, max_output: None, note: String::new() }, Some(&profiles::Fits::local(false, 32_768)))).unwrap();
        assert!(!local.thinking);
        p.set_selection(&local.code()).unwrap();
        assert_eq!(p.target().err().as_deref(), Some("本地模型还没有运行。"));
        tauri::async_runtime::block_on(p.runtime.activate("ministral14b"));
        let r = p.target().unwrap();
        assert!(matches!(r.target, Target::Mock { thinking: false, bill: None }));
        assert_eq!((r.model.as_str(), r.name.as_str()), ("local:ministral14b", "本地"));

        let s = p.status();
        assert_eq!((s.mode, s.selection.as_str(), s.cloud.len(), s.profiles.len(), s.generating), (Mode::Mock, local.code().as_str(), 5, 7, false));
        assert!(s.keys.iter().any(|k| k.service == Service::DeepSeek && k.saved));
        assert_eq!(s.keys.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["Anthropic", "OpenAI", "Gemini", "Meta", "Aliyun", "DeepSeek"]);
        // a deleted profile falls back to the first
        p.with_db(|c| profiles::delete(c, &local.id)).unwrap();
        assert_eq!(p.status().selection, "profile:flash-max");
    }

    #[test]
    fn a_broken_youzi_db_does_not_panic() {
        let dir = crate::db::tests::temp_dir("youzi-broken");
        std::fs::write(dir.join("youzi.db"), b"not a database at all, definitely").unwrap();
        let p = Youzi::init(&DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        assert!(!p.is_open());
        assert!(p.with_db(|_| Ok(())).unwrap_err().contains("柚子的数据库没有打开"));
        assert!(p.status().error.is_some());
    }
}
