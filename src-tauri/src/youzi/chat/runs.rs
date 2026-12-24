//! The running replies: what streams to the page, the runs in progress (one per conversation), finishing a run exactly once, and quitting (rules: chat.rs).

use super::*;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    Reasoning { text: String },
    Content { text: String },
    /// Reading material in segments: the n-th of `total` steps.
    Reading { current: usize, total: usize, label: String },
    /// A segment's notes so far (replaces earlier text for the same label).
    Note { label: String, content: String },
    /// One lookup in Pomelo, done.
    Query(Query),
    /// The reply's numbered sources so far (all of them).
    Sources { list: Vec<cite::Source> },
    /// The reply's confirmation card, after each proposal.
    Card { card: act::Card },
    /// An earlier reply's pending card, after one of its items was changed (`replace`).
    EarlierCard { card: act::Card },
    /// 改文件: the changes the reply proposes.
    Edit { edit: work::FileEdit },
    /// ASK: a card of questions, then again once answered.
    Ask { ask: ask::Ask },
    /// DevJanitor: the reply's cards so far, after each proposal.
    Janitor { cards: Vec<janitor::Card> },
    /// 委派: the reply's 委派卡 so far, after each one.
    Delegations { list: Vec<super::super::delegate::Delegation> },
    /// Waiting before asking a cloud service again (busy, a burst limit) / asking now.
    Queued { on: bool },
    /// The main conversation: what the question recalled from long ago (recall.rs), or why nothing was.
    Recalled { list: Vec<super::super::recall::Recalled>, note: Option<String>, memories: Vec<UsedMemory> },
    #[serde(rename_all = "camelCase")]
    Done { state: String, error: Option<String>, reasoning_ms: Option<i64> },
}

#[derive(Default)]
pub(super) struct Buf {
    pub(super) content: String,
    pub(super) has_output: bool,
    pub(super) reasoning: String,
    pub(super) reasoning_started: Option<Instant>,
    pub(super) reasoning_ms: Option<i64>,
    pub(super) usage: Option<(i64, i64)>,
    /// Tokens used while reading in segments, added to the reply's.
    pub(super) extra: (i64, i64),
    pub(super) window: Option<i64>,
}

impl Buf {
    pub(super) fn close_reasoning(&mut self) {
        if let (Some(t), None) = (self.reasoning_started, self.reasoning_ms) {
            self.reasoning_ms = Some(t.elapsed().as_millis() as i64);
        }
    }

    pub(super) fn outcome(&mut self, main: bool, state: &'static str, error: Option<String>) -> (Outcome, Option<&'static str>) {
        self.close_reasoning();
        let usage = match (self.usage, self.extra) {
            (u, (0, 0)) => u,
            (Some((p, k)), (ep, ek)) => Some((p + ep, k + ek)),
            (None, e) => Some(e),
        };
        let (content, mood) = if main {
            super::super::talk::split_mood(&self.content)
        } else {
            (self.content.clone(), None)
        };
        let (state, error) = if state == "completed" && content.trim().is_empty() && !self.has_output {
            ("failed", Some("没写出回答".into()))
        } else {
            (state, error)
        };
        (Outcome { content, reasoning: self.reasoning.clone(), reasoning_ms: self.reasoning_ms, state, error, usage, window: self.window }, mood)
    }
}

pub struct Shared {
    pub(super) run_id: i64,
    pub(super) reply_id: i64,
    pub(super) session_id: i64,
    /// The main conversation: its mood line comes off, then the queue goes (talk.rs).
    pub(super) main: bool,
    pub(super) buf: Mutex<Buf>,
    /// Saved and over (finished, failed, 停止): also what ends an engine call still running (skills/enginekit.rs).
    pub(super) done: Arc<AtomicBool>,
    pub(super) channel: Channel<StreamEvent>,
    /// Reading in segments now (also in the status: a page that lost the stream still shows it).
    pub(super) reading: Mutex<Option<Reading>>,
    /// Waiting before asking a cloud service again (also in the status).
    pub(super) queued: AtomicBool,
    /// ASK: waiting for my answer (also in the status).
    pub(super) ask: ask::Gate,
    /// Excel 工具箱's and Word 工具箱's changes so far in this reply (drafts.rs): kept here, not with the task, so the
    /// reply's end lands them even after 停止 (`finalize`). Locked inside youzi.db's `with_db`, never around it.
    pub(super) draft: Mutex<super::super::drafts::Draft>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub current: usize,
    pub total: usize,
    pub label: String,
}

pub(super) struct Active {
    run_id: i64,
    session_id: i64,
    /// "cloud:<id>"
    model: String,
    shared: Arc<Shared>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

/// A reply being written (the status: what the pages show and can stop).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub run: i64,
    pub session: i64,
    /// Always "reply" (the page's type still has "summary", which no longer runs).
    pub kind: &'static str,
    pub model: String,
    /// Reading material in segments: where it is.
    pub reading: Option<Reading>,
    /// Waiting before asking a cloud service again.
    pub queued: bool,
    /// ASK: waiting for my answer.
    pub asking: bool,
}

/// Replies being written: one slot per conversation.
#[derive(Default)]
pub struct Runs {
    active: Mutex<Vec<Active>>,
}

impl Runs {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Anything at all being written.
    pub fn busy(&self) -> bool {
        !self.lock().is_empty()
    }
    /// The conversation's slot is taken.
    pub fn busy_in(&self, session_id: i64) -> bool {
        self.lock().iter().any(|a| a.session_id == session_id)
    }
    /// Some run uses `model` ("cloud:<id>").
    pub fn using(&self, model: &str) -> bool {
        self.lock().iter().any(|a| a.model == model)
    }
    pub fn holds(&self, run_id: i64) -> bool {
        self.lock().iter().any(|a| a.run_id == run_id)
    }
    /// What is being written in `session`.
    pub fn run_in(&self, session_id: i64) -> Option<i64> {
        self.lock().iter().find(|a| a.session_id == session_id).map(|a| a.run_id)
    }
    pub fn list(&self) -> Vec<ActiveRun> {
        self.lock()
            .iter()
            .map(|a| {
                let s = &a.shared;
                ActiveRun { run: a.run_id, session: a.session_id, kind: "reply", model: a.model.clone(), reading: s.reading.lock().unwrap_or_else(|e| e.into_inner()).clone(), queued: s.queued.load(Ordering::SeqCst), asking: s.ask.waiting() }
            })
            .collect()
    }
    pub fn occupy(&self, run_id: i64, session_id: i64, model: &str, shared: Arc<Shared>) {
        self.lock().push(Active { run_id, session_id, model: model.to_string(), shared, task: None });
    }
    pub fn attach(&self, run_id: i64, task: tauri::async_runtime::JoinHandle<()>) {
        if let Some(a) = self.lock().iter_mut().find(|a| a.run_id == run_id) {
            a.task = Some(task);
        }
    }
    /// Frees `run_id`'s slot if it still holds one.
    pub fn release(&self, run_id: i64) {
        self.lock().retain(|a| a.run_id != run_id);
    }
    /// ASK: my answer, to the reply waiting for it; that reply, if one was.
    pub(super) fn answer(&self, run_id: i64, ask_id: i64, said: ask::Said) -> Option<Arc<Shared>> {
        self.lock().iter().find(|a| a.run_id == run_id).map(|a| a.shared.clone()).filter(|s| s.ask.answer(ask_id, said))
    }
    pub(super) fn take(&self, run_id: i64) -> Option<Active> {
        let mut g = self.lock();
        let i = g.iter().position(|a| a.run_id == run_id)?;
        Some(g.remove(i))
    }
    fn take_all(&self) -> Vec<Active> {
        std::mem::take(&mut *self.lock())
    }
}

/// Ends whatever holds the slot (stop / quit).
pub(super) fn end_active(app: &AppHandle, a: Active, state: &'static str) {
    if let Some(t) = &a.task {
        t.abort();
    }
    finalize(app, &a.shared, state, None);
}

/// 插话 (talk.rs): the reply being written in `session` stops, kept and marked interrupted; its open card goes.
pub(crate) fn interrupt(app: &AppHandle, session: i64) {
    let st = app.state::<AppState>();
    let run = st.youzi.runs.run_in(session);
    if let Some(a) = run.and_then(|r| st.youzi.runs.take(r)) {
        let run = a.run_id;
        end_active(app, a, "interrupted");
        let _ = st.youzi.with_db(|c| ask::cancel_run(c, run));
    }
}

/// The reply's end (done, failed or 停止): its file written if 柚子 writes it itself (drafts.rs `land`), the card to the
/// page.
pub(super) fn land(app: &AppHandle, shared: &Shared) {
    use super::super::drafts;
    let st = app.state::<AppState>();
    let place = super::super::fileundo::Place::of(app);
    let Ok(Some(l)) = st.youzi.with_db(|c| drafts::landing(c, &shared.draft.lock().unwrap_or_else(|e| e.into_inner()))) else { return };
    let Ok(w) = drafts::Writing::begin(l.run_id) else { return };
    let r = drafts::write_landing(&place, &l);
    if let Ok(edit) = st.youzi.with_db(|c| drafts::landed(c, &l, &r)) {
        let _ = shared.channel.send(StreamEvent::Edit { edit });
    }
    drop(w);
}

/// Saves the outcome once, tells the page, frees the slot. The main conversation's reply loses its mood line, then
/// the queue may go (talk.rs).
pub(super) fn finalize(app: &AppHandle, shared: &Shared, state: &'static str, error: Option<String>) {
    if shared.done.swap(true, Ordering::SeqCst) {
        return;
    }
    land(app, shared);
    let st = app.state::<AppState>();
    let (outcome, mood) = shared.buf.lock().unwrap_or_else(|e| e.into_inner()).outcome(shared.main, state, error);
    let state = outcome.state;
    let saved = st.youzi.with_db(|c| {
        finish(c, shared.run_id, shared.reply_id, &outcome)?;
        if mood.is_some() {
            super::super::talk::set_mood(c, shared.reply_id, mood)?;
        }
        Ok(())
    });
    // quitting leaves its card open (answered later, it goes as a new message)
    if state != "interrupted" {
        let _ = st.youzi.with_db(|c| ask::cancel_run(c, shared.run_id));
    }
    let error = match (&saved, outcome.error.clone()) {
        (Err(e), None) => Some(format!("回复没能保存：{e}")),
        (_, e) => e,
    };
    // the slot is free before the page hears it ended (it may send the queue at once)
    st.youzi.runs.release(shared.run_id);
    let _ = shared.channel.send(StreamEvent::Done { state: state.into(), error, reasoning_ms: outcome.reasoning_ms });
    st.youzi.changed();
    if shared.main && state != "interrupted" {
        super::super::talk::after_reply(app, shared.session_id);
    } else if state != "interrupted" {
        // a 定时 result waiting for this 子对话's reply joins now (talk.rs)
        super::super::talk::flush_joins(app);
    }
}


/// App quitting: keep what arrived, marked interrupted.
pub fn shutdown(app: &AppHandle) {
    let st = app.state::<AppState>();
    for a in st.youzi.runs.take_all() {
        end_active(app, a, "interrupted");
    }
}
