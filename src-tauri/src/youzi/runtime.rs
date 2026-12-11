//! Local model services: the embedding (127.0.0.1:8081) and rerank (8082) services, small MLX
//! models; this Mac runs no language (chat) model.
//! - Everything goes through `~/Documents/Studio/LLM/scripts/llmctl.sh` and the manifest
//!   `config/models.json` (catalog.rs); each service runs the model chosen in settings (else the
//!   manifest's first of its kind). Pomelo always passes the kind to `status` / `stop`.
//! - Status: each local API is polled every few seconds (`/health`, `/v1/models`); `llmctl.sh
//!   status <kind>` runs only on first use, when the API changes state, every 60 s (10 s while
//!   the two disagree) and after operations. Only models the script manages count as running.
//! - Real mode starts both services when Pomelo launches (`autostart`, in the background) and
//!   `ensure` starts one again on demand (after the user stopped it). Pomelo starts them with
//!   `--by pomelo` and only ever stops those on its own (status line "By: pomelo"), when Pomelo
//!   quits. Anything started another way is left alone. No idle stops.
//! - Mock mode (dev builds, tests, scratch data dirs): the built-in catalog and simulated
//!   operations — never a script, never a request, nothing started at launch.
//! These controls serve the UI and the menu bar only; they are never AI tools.

use super::catalog::{self, Catalog, ServiceModel};
use super::Mode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const READY_TIMEOUT: Duration = Duration::from_secs(45);
/// `llmctl.sh start … --by OWNER`: marks what Pomelo may stop on its own.
const OWNER: &str = "pomelo";
const SCRIPT_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

#[derive(Debug, Clone)]
pub struct LlmPaths {
    pub root: PathBuf,
    pub manifest: PathBuf,
    pub llmctl: PathBuf,
    pub logs: PathBuf,
}

impl LlmPaths {
    pub fn new(home: &Path) -> Self {
        let root = home.join("Documents/Studio/LLM");
        LlmPaths { manifest: root.join("config/models.json"), llmctl: root.join("scripts/llmctl.sh"), logs: root.join("logs"), root }
    }
}

/// The two local services.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Svc {
    Embedding,
    Rerank,
}

impl Svc {
    pub const ALL: [Svc; 2] = [Svc::Embedding, Svc::Rerank];

    /// The kind name llmctl.sh and the manifest use.
    pub fn arg(self) -> &'static str {
        match self {
            Svc::Embedding => "embedding",
            Svc::Rerank => "rerank",
        }
    }
    pub fn port(self) -> u16 {
        match self {
            Svc::Embedding => 8081,
            Svc::Rerank => 8082,
        }
    }
    pub fn root(self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }
    pub fn label(self) -> &'static str {
        match self {
            Svc::Embedding => "向量服务",
            Svc::Rerank => "重排服务",
        }
    }
    pub fn noun(self) -> &'static str {
        match self {
            Svc::Embedding => "向量模型",
            Svc::Rerank => "重排模型",
        }
    }
    fn idx(self) -> usize {
        self as usize
    }
    fn models(self, c: &Catalog) -> &[ServiceModel] {
        match self {
            Svc::Embedding => &c.embedding,
            Svc::Rerank => &c.rerank,
        }
    }
    fn issue_kind(self) -> IssueKind {
        match self {
            Svc::Embedding => IssueKind::Embedding,
            Svc::Rerank => IssueKind::Rerank,
        }
    }
}

// ---------- status pieces ----------

/// What a service answers on its root URL.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Probe {
    Offline,
    /// Answered but not ready.
    Loading,
    /// `/health` 200; the key from `/v1/models` when read.
    Ready(Option<String>),
}

/// A service as `llmctl.sh status <kind>` reports it: which model runs and who started it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ServiceScript {
    running: Option<String>,
    ours: bool,
}

impl ServiceScript {
    /// First line: "Running: KEY (PID N)" or a "No managed …" line; "By: NAME" below it.
    fn parse(out: &str) -> Self {
        let first = out.lines().next().unwrap_or("");
        match first.strip_prefix("Running: ").and_then(|r| r.split(' ').next()) {
            Some(key) if !key.is_empty() => ServiceScript { running: Some(key.into()), ours: out.lines().any(|l| l.trim() == format!("By: {OWNER}")) },
            _ => ServiceScript::default(),
        }
    }
}

/// When the API-derived status must be confirmed by the control script.
#[derive(Debug, Default)]
struct Schedule {
    last_probe: Option<Probe>,
    last_check: Option<Instant>,
}

impl Schedule {
    const STEADY: Duration = Duration::from_secs(60);
    const UNSETTLED: Duration = Duration::from_secs(10);

    fn needs(&mut self, probe: &Probe, unsettled: bool, now: Instant) -> bool {
        let need = match self.last_check {
            None => true,
            Some(t) => self.last_probe.as_ref() != Some(probe) || now.duration_since(t) >= if unsettled { Self::UNSETTLED } else { Self::STEADY },
        };
        self.last_probe = Some(probe.clone());
        need
    }
    /// Records an attempt (successful or not) so a failing script isn't rerun every poll.
    fn checked(&mut self, now: Instant) {
        self.last_check = Some(now);
    }
    fn reset(&mut self) {
        *self = Schedule::default();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceState {
    Stopped,
    Starting,
    Running,
}

impl ServiceState {
    /// `loaded`: the script reports a running process; None = not asked yet.
    fn resolve(probe: &Probe, loaded: Option<bool>) -> Self {
        match (loaded, probe) {
            (Some(false), _) => ServiceState::Stopped,
            (Some(true), Probe::Ready(_)) => ServiceState::Running,
            (Some(true), _) => ServiceState::Starting,
            (None, Probe::Ready(_)) => ServiceState::Running,
            (None, Probe::Loading) => ServiceState::Starting,
            (None, Probe::Offline) => ServiceState::Stopped,
        }
    }
}

// ---------- issues ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    OpenCatalog,
    OpenServiceLog { service: Svc },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueKind {
    /// The manifest can't be read or doesn't validate; cleared once it does.
    Catalog,
    /// Any problem of that service (a failed status check of it clears itself too).
    Embedding,
    Rerank,
}

/// A problem phrased for the user: what happened, why, what next. Raw output stays in `details`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub kind: IssueKind,
    pub title: String,
    pub message: String,
    pub details: Option<String>,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone)]
pub struct ControlResult {
    pub code: i32,
    pub output: String,
}

fn details(command: &str, result: Option<&ControlResult>, error: Option<&str>) -> String {
    let mut lines = vec![command.to_string()];
    match (result, error) {
        (Some(r), _) => {
            if !r.output.is_empty() {
                lines.push(r.output.clone());
            }
            lines.push(format!("退出码 {}", r.code));
        }
        (None, Some(e)) => lines.push(e.into()),
        (None, None) => {}
    }
    lines.join("\n")
}

fn explain<S: AsRef<str>>(output: &str, rules: &[(&str, S)], fallback: &str) -> String {
    let lower = output.to_lowercase();
    rules.iter().find(|(needle, _)| lower.contains(&needle.to_lowercase())).map_or(fallback.into(), |(_, e)| e.as_ref().into())
}

const NO_SCRIPT: &str = "没能运行控制脚本 llmctl.sh。请确认 ~/Documents/Studio/LLM 目录完好，再重试。";

impl Issue {
    fn catalog(detail: &str) -> Self {
        Issue {
            kind: IssueKind::Catalog,
            title: "模型清单有误".into(),
            message: format!("{}。修改 ~/Documents/Studio/LLM/config/models.json 并保存后会自动重新读取。", detail.trim_start_matches("模型清单有误：")),
            details: Some(detail.into()),
            actions: vec![Action::OpenCatalog],
        }
    }

    /// `action`: start | switch | stop | status; `command`: what ran (for the details).
    fn service_command(svc: Svc, action: &str, command: &str, result: Option<&ControlResult>, error: Option<&str>) -> Self {
        let title = match action {
            "stop" => format!("无法停止{}", svc.label()),
            "status" => format!("无法查询{}状态", svc.label()),
            _ => format!("无法启动{}", svc.label()),
        };
        let output = result.map_or("", |r| r.output.as_str());
        let message = if result.is_none() { NO_SCRIPT.to_string() } else { explain_service_control(svc, output) };
        let mut actions = vec![Action::OpenServiceLog { service: svc }];
        if output.contains("Model manifest") {
            actions.push(Action::OpenCatalog);
        }
        Issue { kind: svc.issue_kind(), title, message, details: Some(details(command, result, error)), actions }
    }

    fn no_service_model(svc: Svc) -> Self {
        Issue {
            kind: svc.issue_kind(),
            title: format!("无法启动{}", svc.label()),
            message: format!("模型清单里没有{}。在 ~/Documents/Studio/LLM/config/models.json 里加上后会自动重新读取。", svc.noun()),
            details: None,
            actions: vec![Action::OpenCatalog],
        }
    }
}

/// Known `llmctl.sh` messages → reason and next step.
pub fn explain_service_control(svc: Svc, output: &str) -> String {
    let (label, noun, port) = (svc.label(), svc.noun(), svc.port());
    explain(
        output,
        &[
            ("is occupied", format!("{port} 端口已被其他程序占用，{label}没有启动。可以先退出占用端口的程序，再重试。")),
            (&format!("Another {} model is running", svc.arg()), format!("另一个{noun}已经在 {port} 端口运行（不是柚儿园启动的）。先停掉它再重试。")),
            ("Another llmctl operation is running", format!("{label}的另一个操作还在进行。请稍等片刻再试。")),
            ("did not stop within", format!("{label} 60 秒内没有停下来。请稍后重试。")),
            ("exited during startup", format!("{label}启动后立刻退出了。可以打开服务日志查看原因，常见原因是内存不足或模型文件损坏。")),
            ("Model files are missing", format!("找不到{noun}文件。请检查模型清单里的路径是否正确。")),
            (&format!("No {} model in", svc.arg()), format!("模型清单里没有{noun}。")),
            ("Unknown model", format!("模型清单中没有这个{noun}。请检查清单，或选择其他模型。")),
            ("Model manifest", "模型清单有误，所以没有执行操作。请打开清单修改后重试。".to_string()),
            ("MLX runtime is missing", "找不到 MLX 运行环境。请检查 ~/Documents/Studio/LLM/runtimes。".to_string()),
            ("Could not stop managed process", format!("无法停止{label}的进程。请稍后重试。")),
            ("control lock", "模型控制锁处于异常状态。请稍等片刻再试。".to_string()),
        ],
        "控制脚本报告了错误。可以查看技术详情里的原始输出，或打开服务日志。",
    )
}

// ---------- the runtime ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub state: ServiceState,
    pub working: bool,
    pub text: String,
    pub issue: Option<Issue>,
    /// The model this service runs (the one chosen in settings, else the manifest's first of its
    /// kind); None: the manifest lists none.
    pub model: Option<ServiceModel>,
    /// The manifest's models of this kind (the settings menu).
    pub models: Vec<ServiceModel>,
    /// Started by Pomelo: stopped when Pomelo quits.
    pub ours: bool,
}

/// The manifest as last read. A broken file keeps the last good lists so running models stay
/// usable while it is being edited.
#[derive(Debug, Default)]
struct Cat {
    catalog: Catalog,
    error: Option<String>,
    stamp: Option<(u64, SystemTime)>,
    checked: bool,
}

#[derive(Debug)]
struct Service {
    state: ServiceState,
    working: bool,
    issue: Option<Issue>,
    /// The issue came from a status check (cleared by the next good check, not "需要处理").
    check_issue: bool,
    /// What the script last said (None: not asked yet).
    script: Option<ServiceScript>,
    schedule: Schedule,
    refreshing: bool,
}

impl Service {
    fn new() -> Self {
        Service { state: ServiceState::Stopped, working: false, issue: None, check_issue: false, script: None, schedule: Schedule::default(), refreshing: false }
    }
    fn ours(&self) -> bool {
        self.script.as_ref().is_some_and(|s| s.ours)
    }
}

pub struct Runtime {
    mode: Mode,
    pub llm: LlmPaths,
    cat: Mutex<Cat>,
    services: [Mutex<Service>; 2],
    /// The model chosen in settings for each service (youzi.db `model.embedding` / `model.rerank`).
    chosen: Mutex<[Option<String>; 2]>,
    /// Real mode only: short-timeout client for the local status endpoints (never via a proxy).
    http: Option<reqwest::Client>,
}

impl Runtime {
    pub fn new(mode: Mode, llm: LlmPaths) -> Self {
        let http = (mode == Mode::Real).then(|| reqwest::Client::builder().no_proxy().timeout(Duration::from_millis(1500)).build().expect("http client"));
        let cat = if mode == Mode::Mock { Cat { catalog: catalog::preview(), checked: true, ..Cat::default() } } else { Cat::default() };
        Runtime { mode, llm, cat: Mutex::new(cat), services: [Mutex::new(Service::new()), Mutex::new(Service::new())], chosen: Mutex::new([None, None]), http }
    }

    pub fn is_mock(&self) -> bool {
        self.mode == Mode::Mock
    }

    fn svc(&self, svc: Svc) -> std::sync::MutexGuard<'_, Service> {
        self.services[svc.idx()].lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The manifest (re-read when its size or modification time changed) and its problem, if any.
    fn catalog(&self) -> (Catalog, Option<String>) {
        let mut c = self.cat.lock().unwrap_or_else(|e| e.into_inner());
        if self.mode == Mode::Real {
            let stamp = std::fs::metadata(&self.llm.manifest).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
            if !c.checked || stamp != c.stamp {
                c.checked = true;
                c.stamp = stamp;
                match std::fs::read_to_string(&self.llm.manifest) {
                    Err(_) => c.error = Some(format!("模型清单有误：找不到或无法读取 {}", self.llm.manifest.display())),
                    Ok(text) => match catalog::parse(&text) {
                        Ok(list) => {
                            c.catalog = list;
                            c.error = None;
                        }
                        Err(e) => c.error = Some(e),
                    },
                }
            }
        }
        (c.catalog.clone(), c.error.clone())
    }

    /// The manifest's problem for the page (`Status.catalogIssue`); None while it reads fine.
    pub fn catalog_issue(&self) -> Option<Issue> {
        self.catalog().1.as_deref().map(Issue::catalog)
    }

    /// The model a service runs: the chosen one while the manifest lists it, else its first.
    pub fn service_model(&self, svc: Svc) -> Option<ServiceModel> {
        let catalog = self.catalog().0;
        let models = svc.models(&catalog);
        let chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner())[svc.idx()].clone();
        chosen.and_then(|k| models.iter().find(|m| m.key == k)).or(models.first()).cloned()
    }

    pub fn choose(&self, svc: Svc, key: Option<String>) {
        self.chosen.lock().unwrap_or_else(|e| e.into_inner())[svc.idx()] = key;
    }

    /// The service's log: the running model's, else the manifest model's.
    pub fn service_log(&self, svc: Svc) -> Option<PathBuf> {
        let running = self.svc(svc).script.as_ref().and_then(|s| s.running.clone());
        running.or_else(|| self.service_model(svc).map(|m| m.key)).map(|k| self.llm.logs.join(format!("{k}.log")))
    }

    pub fn service_status(&self, svc: Svc) -> ServiceStatus {
        let model = self.service_model(svc);
        let s = self.svc(svc);
        let text = if s.working {
            "正在处理…"
        } else if s.issue.is_some() && !s.check_issue {
            "需要处理"
        } else {
            match s.state {
                ServiceState::Stopped => "未运行",
                ServiceState::Starting => "正在启动…",
                ServiceState::Running => "已就绪",
            }
        };
        let models = svc.models(&self.catalog().0).to_vec();
        ServiceStatus { state: s.state, working: s.working, text: text.into(), issue: s.issue.clone(), model, models, ours: s.ours() }
    }

    async fn probe(&self, root: &str, read_key: bool) -> Probe {
        let Some(http) = &self.http else { return Probe::Offline };
        let Ok(r) = http.get(format!("{root}/health")).send().await else { return Probe::Offline };
        if r.status() != 200 {
            return Probe::Loading;
        }
        if !read_key {
            return Probe::Ready(None);
        }
        let key = async {
            let r = http.get(format!("{root}/v1/models")).send().await.ok()?;
            if r.status() != 200 {
                return None;
            }
            let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.ok()?).ok()?;
            v["data"][0]["id"].as_str().map(String::from)
        }
        .await;
        Probe::Ready(key)
    }

    pub fn dismiss(&self, kind: IssueKind) {
        match kind {
            IssueKind::Embedding => self.svc(Svc::Embedding).issue = None,
            IssueKind::Rerank => self.svc(Svc::Rerank).issue = None,
            // the manifest's problem goes once the file reads fine
            IssueKind::Catalog => {}
        }
    }

    pub async fn service_refresh(&self, svc: Svc, confirm: bool) {
        if self.mode == Mode::Mock {
            return;
        }
        {
            let mut s = self.svc(svc);
            if s.working || s.refreshing {
                return;
            }
            s.refreshing = true;
        }
        let probe = self.probe(&svc.root(), false).await;
        let need = {
            let mut s = self.svc(svc);
            let unsettled = s.script.as_ref().is_some_and(|x| x.running.is_some()) && probe == Probe::Offline;
            let need = s.schedule.needs(&probe, unsettled, Instant::now()) || confirm;
            if need {
                s.schedule.checked(Instant::now());
            }
            need
        };
        let command = format!("llmctl.sh status {}", svc.arg());
        let checked = if need { Some(run_script(&self.llm.llmctl, &["status", svc.arg()], &self.llm.root).await) } else { None };
        let mut s = self.svc(svc);
        s.refreshing = false;
        if s.working {
            return;
        }
        match checked {
            Some(Ok(r)) if r.code == 0 => {
                s.script = Some(ServiceScript::parse(&r.output));
                if s.check_issue {
                    (s.issue, s.check_issue) = (None, false);
                }
            }
            Some(res) if s.issue.is_none() || s.check_issue => {
                s.issue = Some(match &res {
                    Ok(r) => Issue::service_command(svc, "status", &command, Some(r), None),
                    Err(e) => Issue::service_command(svc, "status", &command, None, Some(e)),
                });
                s.check_issue = true;
            }
            _ => {}
        }
        s.state = ServiceState::resolve(&probe, s.script.as_ref().map(|x| x.running.is_some()));
    }

    /// `action`: start | switch (to the chosen model, marked as Pomelo's) | stop.
    pub async fn service_control(&self, svc: Svc, action: &str) {
        let model = self.service_model(svc);
        {
            let mut s = self.svc(svc);
            if s.working {
                return;
            }
            if action != "stop" && model.is_none() {
                (s.issue, s.check_issue) = (Some(Issue::no_service_model(svc)), false);
                return;
            }
            s.working = true;
            s.issue = None;
        }
        let key = model.map(|m| m.key).unwrap_or_default();
        if self.mode == Mode::Mock {
            tokio::time::sleep(Duration::from_millis(600)).await;
            let mut s = self.svc(svc);
            if action != "stop" {
                s.state = ServiceState::Running;
                s.script = Some(ServiceScript { running: Some(key), ours: true });
            } else {
                s.state = ServiceState::Stopped;
                s.script = Some(ServiceScript::default());
            }
        } else {
            let args: Vec<&str> = if action == "stop" { vec!["stop", svc.arg()] } else { vec![action, &key, "--by", OWNER] };
            let command = format!("llmctl.sh {}", args.join(" "));
            let res = run_script(&self.llm.llmctl, &args, &self.llm.root).await;
            let failed = match &res {
                Ok(r) if r.code == 0 => None,
                Ok(r) => Some(Issue::service_command(svc, action, &command, Some(r), None)),
                Err(e) => Some(Issue::service_command(svc, action, &command, None, Some(e))),
            };
            let mut s = self.svc(svc);
            (s.issue, s.check_issue) = (failed, false);
        }
        {
            let mut s = self.svc(svc);
            s.working = false;
            s.schedule.reset();
        }
        self.service_refresh(svc, false).await;
    }

    /// What Pomelo started and still runs (llmctl.sh kinds): stopped when Pomelo quits.
    fn ours(&self) -> Vec<&'static str> {
        Svc::ALL.into_iter().filter(|s| self.svc(*s).ours()).map(Svc::arg).collect()
    }

    /// Pomelo is quitting: stops the services it started without waiting for them.
    pub fn stop_ours_on_exit(&self) {
        if self.mode == Mode::Mock {
            return;
        }
        for kind in self.ours() {
            let _ = std::process::Command::new("/bin/sh")
                .arg(&self.llm.llmctl)
                .args(["stop", kind])
                .current_dir(&self.llm.root)
                .env("PATH", SCRIPT_PATH)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }

    /// Pomelo launched: real mode starts both services (each in the background; a failure stays
    /// in its issue). Mock mode starts nothing.
    pub fn autostarts(&self) -> bool {
        self.mode == Mode::Real
    }

    /// Makes the service answer with the chosen model, starting it if needed (waits up to 45 s).
    pub async fn ensure(&self, svc: Svc) -> Result<ServiceModel, String> {
        let model = self.service_model(svc).ok_or_else(|| format!("模型清单里没有{}，{}用不了。", svc.noun(), svc.label()))?;
        let failed = |i: Issue| format!("{}：{}", i.title, i.message);
        if self.mode == Mode::Mock {
            let running = self.svc(svc).script.as_ref().and_then(|s| s.running.clone());
            if self.service_status(svc).state != ServiceState::Running || running.as_deref() != Some(model.key.as_str()) {
                self.service_control(svc, "start").await;
            }
            return self.service_status(svc).issue.map_or(Ok(model), |i| Err(failed(i)));
        }
        let serves = |probe: Probe| match probe {
            Probe::Ready(Some(a)) if a != model.key => Some(Err(format!("{}（127.0.0.1:{}）运行的是 {a}，不是选的 {}。", svc.label(), svc.port(), model.key))),
            Probe::Ready(_) => Some(Ok(model.clone())),
            _ => None,
        };
        let action = match serves(self.probe(&svc.root(), true).await) {
            // another model of Pomelo's runs (the choice changed): switch it
            Some(Err(_)) if self.svc(svc).ours() => "switch",
            Some(r) => return r,
            None => "start",
        };
        self.service_control(svc, action).await;
        if let Some(i) = self.service_status(svc).issue.filter(|_| !self.svc(svc).check_issue) {
            return Err(failed(i));
        }
        let deadline = Instant::now() + READY_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(r) = serves(self.probe(&svc.root(), true).await) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        Err(format!("{}（127.0.0.1:{}）没有在 45 秒内就绪。", svc.label(), svc.port()))
    }
}

/// Runs a control script with a plain PATH from the LLM folder (output never holds our pipes:
/// llmctl.sh starts servers with nohup into their own logs).
async fn run_script(script: &Path, args: &[&str], cwd: &Path) -> Result<ControlResult, String> {
    let (script, cwd) = (script.to_path_buf(), cwd.to_path_buf());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new("/bin/sh")
            .arg(&script)
            .args(&args)
            .current_dir(&cwd)
            .env("PATH", SCRIPT_PATH)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        let mut text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let err = String::from_utf8_lossy(&out.stderr);
        if !err.trim().is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(err.trim());
        }
        Ok(ControlResult { code: out.status.code().unwrap_or(-1), output: text })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines() {
        let s = ServiceScript::parse("Running: jina-reranker-v3.5 (PID 9)\nBy: pomelo\nAPI: http://127.0.0.1:8082/v1");
        assert_eq!(s, ServiceScript { running: Some("jina-reranker-v3.5".into()), ours: true });
        assert!(!ServiceScript::parse("Running: e (PID 9)\nBy: claude-test").ours);
        assert_eq!(ServiceScript::parse("No managed embedding model is running."), ServiceScript::default());
        assert_eq!(ServiceScript::parse("No managed rerank model is running (stale PID record)."), ServiceScript::default());
        assert_eq!(ServiceScript::parse(""), ServiceScript::default());
    }

    #[test]
    fn schedule_checks_on_change_and_by_interval() {
        let mut s = Schedule::default();
        let t0 = Instant::now();
        assert!(s.needs(&Probe::Offline, false, t0)); // first use
        s.checked(t0);
        assert!(!s.needs(&Probe::Offline, false, t0 + Duration::from_secs(5)));
        assert!(s.needs(&Probe::Loading, false, t0 + Duration::from_secs(6))); // state changed
        s.checked(t0 + Duration::from_secs(6));
        assert!(!s.needs(&Probe::Loading, true, t0 + Duration::from_secs(10)));
        assert!(s.needs(&Probe::Loading, true, t0 + Duration::from_secs(17))); // unsettled: 10 s
        s.checked(t0 + Duration::from_secs(17));
        assert!(!s.needs(&Probe::Loading, false, t0 + Duration::from_secs(70)));
        assert!(s.needs(&Probe::Loading, false, t0 + Duration::from_secs(78))); // steady: 60 s
    }

    #[test]
    fn service_state() {
        assert_eq!(ServiceState::resolve(&Probe::Ready(None), Some(false)), ServiceState::Stopped);
        assert_eq!(ServiceState::resolve(&Probe::Offline, Some(true)), ServiceState::Starting);
        assert_eq!(ServiceState::resolve(&Probe::Ready(None), Some(true)), ServiceState::Running);
        assert_eq!(ServiceState::resolve(&Probe::Offline, None), ServiceState::Stopped);
    }

    #[test]
    fn issues_explain_script_output() {
        let r = ControlResult { code: 1, output: "Port 8082 is occupied; no model was started.".into() };
        let i = Issue::service_command(Svc::Rerank, "start", "llmctl.sh start rr --by pomelo", Some(&r), None);
        assert_eq!((i.kind, i.title.as_str()), (IssueKind::Rerank, "无法启动重排服务"));
        assert!(i.message.starts_with("8082 端口已被其他程序占用，重排服务没有启动"));
        assert_eq!(i.actions, vec![Action::OpenServiceLog { service: Svc::Rerank }]);
        assert_eq!(i.details.as_deref(), Some("llmctl.sh start rr --by pomelo\nPort 8082 is occupied; no model was started.\n退出码 1"));
        let i = Issue::service_command(Svc::Embedding, "stop", "llmctl.sh stop embedding", None, Some("spawn failed"));
        assert_eq!(i.title, "无法停止向量服务");
        assert!(i.message.contains("没能运行控制脚本") && i.message.contains("~/Documents/Studio/LLM"));
        let r = ControlResult { code: 1, output: "Model manifest /x/models.json: version 2 is not supported (expected 3)".into() };
        assert!(Issue::service_command(Svc::Embedding, "start", "x", Some(&r), None).actions.contains(&Action::OpenCatalog));
        let explained = |svc, out: &str| explain_service_control(svc, out);
        assert!(explained(Svc::Embedding, "Another embedding model is running (x, PID 3). Use switch or stop first.").contains("另一个向量模型已经在 8081 端口运行"));
        assert!(explained(Svc::Rerank, "Another llmctl operation is running (PID 7).").contains("重排服务的另一个操作还在进行"));
        assert!(explained(Svc::Rerank, "The service exited during startup. See /x/logs/rr.log").contains("启动后立刻退出了"));
        assert!(explained(Svc::Embedding, "Model files are missing for emb under /x/models/embedding/emb").contains("找不到向量模型文件"));
        assert!(explained(Svc::Embedding, "The MLX runtime is missing: /x/runtimes/venv/bin/python").contains("MLX 运行环境"));
        assert!(explained(Svc::Rerank, "Unknown model: rr (not in /x)").contains("没有这个重排模型"));
        assert!(explained(Svc::Rerank, "Could not stop managed process 12.").contains("无法停止重排服务的进程"));
        assert!(explained(Svc::Rerank, "Could not acquire control lock: /x").contains("控制锁"));
        assert!(explained(Svc::Rerank, "weird").contains("技术详情"));
        assert!(Issue::no_service_model(Svc::Embedding).message.contains("模型清单里没有向量模型"));
        let c = Issue::catalog("模型清单有误：不支持版本 2，应为 3");
        assert_eq!((c.kind, c.message.as_str()), (IssueKind::Catalog, "不支持版本 2，应为 3。修改 ~/Documents/Studio/LLM/config/models.json 并保存后会自动重新读取。"));
    }

    #[test]
    fn mock_mode_simulates_without_scripts() {
        tauri::async_runtime::block_on(async {
            let rt = Runtime::new(Mode::Mock, LlmPaths::new(Path::new("/nonexistent-home")));
            assert!(!rt.autostarts() && rt.catalog_issue().is_none());
            let s = rt.service_status(Svc::Rerank);
            assert_eq!((s.text.as_str(), s.model.unwrap().name.as_str(), s.ours), ("未运行", "jina-reranker-v3.5", false));
            rt.service_control(Svc::Embedding, "start").await;
            assert_eq!(rt.service_status(Svc::Embedding).text, "已就绪");
            assert_eq!(rt.ensure(Svc::Rerank).await.unwrap().key, "mock-reranker"); // started on demand
            assert!(rt.service_status(Svc::Rerank).ours);
            assert_eq!(rt.ours(), vec!["embedding", "rerank"]); // both stopped when Pomelo quits
            rt.service_control(Svc::Rerank, "stop").await;
            assert_eq!(rt.service_status(Svc::Rerank).state, ServiceState::Stopped);
            assert_eq!(rt.ours(), vec!["embedding"]);
            // a manual stop: the next use starts it again
            assert!(rt.ensure(Svc::Rerank).await.is_ok());
            assert_eq!(rt.service_status(Svc::Rerank).state, ServiceState::Running);
            // another choice: ensure switches to it
            rt.choose(Svc::Embedding, Some("mock-harrier".into()));
            assert_eq!(rt.ensure(Svc::Embedding).await.unwrap().key, "mock-harrier");
            // one Pomelo didn't start is never stopped on quit
            rt.svc(Svc::Embedding).script = Some(ServiceScript { running: Some("mock-harrier".into()), ours: false });
            assert_eq!(rt.ours(), vec!["rerank"]);
        });
    }

    #[test]
    fn a_broken_manifest_is_an_issue() {
        let dir = crate::db::tests::temp_dir("llm-manifest");
        let rt = Runtime::new(Mode::Real, LlmPaths::new(&dir));
        assert!(rt.catalog_issue().unwrap().message.contains("找不到或无法读取"));
        std::fs::create_dir_all(dir.join("Documents/Studio/LLM/config")).unwrap();
        std::fs::write(&rt.llm.manifest, r#"{"version":2}"#).unwrap();
        let i = rt.catalog_issue().unwrap();
        assert_eq!((i.kind, i.actions.as_slice()), (IssueKind::Catalog, [Action::OpenCatalog].as_slice()));
        assert!(i.message.starts_with("不支持版本 2"));
        assert!(rt.service_model(Svc::Embedding).is_none());
    }

    /// The real llmctl.sh and services (stopped again at the end; both must be stopped before).
    /// POMELO_REAL_LLM=1 cargo test real_services_start_and_stop -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_services_start_and_stop() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let home = std::env::var("HOME").unwrap();
        let rt = Runtime::new(Mode::Real, LlmPaths::new(Path::new(&home)));
        tauri::async_runtime::block_on(async {
            for svc in Svc::ALL {
                let t = Instant::now();
                let m = rt.ensure(svc).await.unwrap();
                rt.service_refresh(svc, true).await;
                let s = rt.service_status(svc);
                println!("{}: {} ready in {:.1} s, {:?}", svc.label(), m.key, t.elapsed().as_secs_f32(), s.text);
                assert!(s.ours && s.state == ServiceState::Running && s.issue.is_none());
                rt.service_control(svc, "stop").await;
                assert_eq!(rt.service_status(svc).state, ServiceState::Stopped);
            }
            rt.ensure(Svc::Embedding).await.unwrap();
            rt.service_refresh(Svc::Embedding, true).await;
            rt.stop_ours_on_exit();
            let t = Instant::now();
            while rt.probe(&Svc::Embedding.root(), false).await != Probe::Offline && t.elapsed() < Duration::from_secs(20) {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            assert_eq!(rt.probe(&Svc::Embedding.root(), false).await, Probe::Offline);
        });
    }
}
