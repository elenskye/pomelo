//! 知识库's building jobs, one at a time (rules: knowledge.rs).

use super::*;

#[derive(Default)]
pub(super) struct Inner {
    /// Sources a build should go through, and whether it may start 8081.
    pub(super) want: HashSet<i64>,
    pub(super) start: bool,
    /// The source being built now.
    pub(super) current: Option<i64>,
    /// From the last scan: folders that can't be found, and those with more than MAX_FILES files.
    pub(super) missing: HashSet<i64>,
    pub(super) truncated: HashSet<i64>,
    /// The last build stopped on this (the embedding service).
    pub(super) error: Option<String>,
}

#[derive(Default)]
pub struct Jobs {
    inner: Mutex<Inner>,
    build: tokio::sync::Mutex<()>,
    scanning: AtomicBool,
}

impl Jobs {
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn finished(&self, done: &HashSet<i64>, r: &Result<(), String>) {
        let mut g = self.lock();
        g.current = None;
        g.want.retain(|s| !done.contains(s));
        if g.want.is_empty() {
            g.start = false;
        }
        g.error = r.clone().err();
    }
}

/// Asks for `sources` to be built in the background.
pub fn request(app: &AppHandle, sources: &[i64], start: bool) {
    {
        let st = app.state::<AppState>();
        let mut g = st.youzi.kb.lock();
        g.want.extend(sources);
        g.start |= start;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run(&app).await });
}

pub(super) async fn run(app: &AppHandle) {
    let jobs = &app.state::<AppState>().youzi.kb;
    loop {
        let Ok(guard) = jobs.build.try_lock() else { return }; // the running build takes the new wants
        let (want, start) = {
            let g = jobs.lock();
            (g.want.clone(), g.start)
        };
        if want.is_empty() {
            return;
        }
        let r = drain(app, &want, start).await;
        jobs.finished(&want, &r);
        drop(guard);
        if jobs.lock().want.is_empty() {
            return;
        }
    }
}

/// Before a question: builds what the scope still needs (starting 8081). While another build runs,
/// the question uses what is ready (and the build takes these sources too).
pub async fn prepare(app: &AppHandle, scope: &Scope) -> Result<(), String> {
    let ids = scope.ids();
    let jobs = &app.state::<AppState>().youzi.kb;
    let Ok(guard) = jobs.build.try_lock() else {
        request(app, &ids.into_iter().collect::<Vec<_>>(), true);
        return Ok(());
    };
    let r = drain(app, &ids, true).await;
    jobs.finished(&ids, &r);
    drop(guard);
    if !jobs.lock().want.is_empty() {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { run(&app).await });
    }
    r
}

/// Compares every folder with what search.db saw, then has new images recognized and builds the changes if 8081 runs anyway.
pub async fn scan(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st.youzi.kb.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    let app2 = app.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || scan_now(&app2.state::<AppState>())).await.ok().and_then(Result::ok);
    st.youzi.kb.scanning.store(false, Ordering::SeqCst);
    if let Some(ids) = ids {
        scans::wake(app);
        if st.youzi.runtime.service_status(Svc::Embedding).state == ServiceState::Running {
            request(app, &ids, false);
        }
    }
}

/// What gone sources left: their passages, their place in 本机识别's queue, what it read in attachments no source holds
/// any more. The sources there are.
pub(super) fn drop_gone(st: &AppState) -> Result<Vec<Source>, String> {
    let (srcs, gone) = st.youzi.with_db(|c| Ok((sources(c, None)?, unheld(c)?)))?;
    let keep: HashSet<i64> = srcs.iter().filter(|s| !s.deleted).map(|s| s.id).collect();
    st.youzi.scans.keep_sources(&keep)?;
    st.search.with_db(|c| {
        keep_sources(c, &keep)?;
        st.youzi.scans.forget(c, &gone)
    })?;
    Ok(srcs)
}

/// A copy was deleted or taken out: what was made from it goes now rather than at the next scan.
pub fn tidy(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = drop_gone(&app.state::<AppState>()) {
            eprintln!("knowledge: {e}");
        }
    });
}

/// Copies just put into the Inbox: 本机识别 reads their PDFs and images first (not one it has read already).
pub(super) fn recognize_first(app: &AppHandle, added: &[i64]) {
    let st = app.state::<AppState>();
    let first = st.youzi.with_db(|c| sources(c, None)).and_then(|srcs| st.search.with_db(|c| unread(c, &srcs, added)));
    if first.and_then(|ids| st.youzi.scans.queue_first(&ids)).is_ok() {
        scans::wake(app);
    }
}

pub(super) fn scan_now(st: &AppState) -> Result<Vec<i64>, String> {
    let srcs = drop_gone(st)?;
    let keep: HashSet<i64> = srcs.iter().filter(|s| !s.deleted).map(|s| s.id).collect();
    let tables: Vec<i64> = st.youzi.with_db(|c| Ok(srcs.iter().filter(|s| s.artifact_id.and_then(|a| files::media_of(c, a).ok()).is_some_and(|m| files::is_table_media(&m))).map(|s| s.id).collect()))?;
    st.search.with_db(|c| {
        rebuild_old_tables(c, &tables)?;
        rebuild_old_subtitles(c, &srcs)
    })?;
    let (mut missing, mut truncated) = (HashSet::new(), HashSet::new());
    for s in srcs.iter().filter(|s| !s.deleted) {
        match (&s.path, s.artifact_id) {
            (Some(p), _) => match walk(Path::new(p)) {
                Ok((seen, cut)) => {
                    st.search.with_db(|c| apply_scan(c, s.id, &seen))?;
                    if cut {
                        truncated.insert(s.id);
                    }
                }
                Err(_) => {
                    missing.insert(s.id);
                }
            },
            (None, Some(a)) => {
                let size: i64 = st.youzi.with_db(|c| c.query_row("SELECT byte_count FROM artifacts WHERE id = ?1", [a], |r| r.get(0)).map_err(err))?;
                st.search.with_db(|c| ensure_web(c, s.id, size))?;
            }
            _ => {}
        }
    }
    st.search.with_db(|c| {
        reread_copies(c, &st.youzi.scans, &srcs)?;
        scans::adopt(c, &st.youzi.scans, &srcs)
    })?;
    let mut g = st.youzi.kb.lock();
    (g.missing, g.truncated) = (missing, truncated);
    Ok(keep.into_iter().collect())
}

/// Scans, then builds one source (it was just added or asked to be rebuilt), starting 8081.
pub(crate) fn scan_and_build(app: &AppHandle, source: i64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        scan(&app).await;
        request(&app, &[source], true);
    });
}
