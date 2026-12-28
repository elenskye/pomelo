//! What a reply may look up and with which tools, and one streamed round of the lookup loop (rules: chat.rs).

use super::*;

/// What this answer may look up in Pomelo; None = nothing to offer (every module hidden…).
pub(crate) struct Lookup {
    pub(super) access: data::Access,
    pub(super) today: String,
    /// The writing part of the system message (act/; empty: nothing may be written).
    pub(super) writing: String,
    /// The skills part (skills/), and whether recommendations get checked.
    pub(super) skilled: String,
    pub(super) verify: bool,
    pub(super) tools: Vec<serde_json::Value>,
    pub(super) deferred: Vec<serde_json::Value>,
    pub(super) preloaded: tools::load::Loaded,
    /// Tokens the definitions take.
    pub(super) cost: i64,
    /// 读文件 is offered: long material goes as an outline and excerpts (skills/files.rs).
    pub(super) reads_files: bool,
    /// DevJanitor's conversation: its own tools, no Pomelo data.
    pub(super) own: bool,
    /// 搜索和回想 is offered: 查数据's part tells of pomelo_search.
    pub(super) searches: bool,
}

impl Lookup {
    /// The lookup part of the system message.
    pub(crate) fn instructions(&self) -> String {
        let mut data = if self.own { String::new() } else { data::instructions(&self.today, &self.access, self.verify) };
        if !self.searches {
            data = data.lines().filter(|l| !l.contains(super::super::cite::SEARCH)).collect::<Vec<_>>().join("\n");
        }
        [data, self.writing.clone(), self.skilled.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
    }
    /// The tools offered (their names) and the tokens their definitions take.
    pub(crate) fn definitions(&self) -> (Vec<String>, i64) {
        (self.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect(), self.cost)
    }
    /// Room kept in the window: the definitions and the results.
    pub(crate) fn kept(&self, window: i64) -> i64 {
        self.cost + context::reserve(window)
    }
}

/// Template tokens around the tool definitions.
pub(super) const TOOLS_OVERHEAD: i64 = 64;
/// Below this the next request must answer (no more lookups).
pub(super) const MIN_ROOM: i64 = 256;

/// Who may be read this time, and today (None: the databases couldn't say — then nothing is read).
pub(crate) fn access_for(app: &AppHandle, route: &Route) -> Option<(data::Access, String)> {
    let st = app.state::<AppState>();
    let (hidden, today, made) = st.with_db(|c| Ok((data::hidden(c), crate::modules::todo::today(c)?, data::made(c)))).ok()?;
    let keys: Vec<String> = made.iter().map(|m| m.key.clone()).collect();
    let mut allowed = st.youzi.with_db(|c| Ok(data::cloud_allowed(c, &keys))).ok()?;
    // Seeker and Rater go to the cloud only when Seeker allows it
    if st.youzi.with_db(|c| super::super::assistants::seeker::cloud_allowed(c)).unwrap_or(false) {
        allowed.push(data::SEEKER.into());
    }
    Some((data::Access { hidden, cloud: route.model.starts_with("cloud:"), cloud_allowed: allowed, made }, today))
}

/// What this reply is offered (tools/), with the definitions' cost; None = nothing to offer.
pub(crate) async fn lookup_plan(app: &AppHandle, access: data::Access, today: String, counter: &Counter, scene: tools::Scene, situation: &tools::Situation) -> Option<Lookup> {
    let st = app.state::<AppState>();
    let mut plan = st.youzi.with_db(|y| Ok(tools::offer(y, st.youzi.env(), &access, scene, situation))).ok().flatten()?;
    let _ = st.with_db(|p| Ok(tools::with_writing(&mut plan, p, &access, &today, scene)));
    let cost = counter.count(&serde_json::to_string(&plan.tools).unwrap_or_default()).await + TOOLS_OVERHEAD;
    let tools::Plan { tools, deferred, preloaded, writing, skilled, verify, reads_files, own, has } = plan;
    Some(Lookup { access, today, writing, skilled, verify, tools, deferred, preloaded, cost, reads_files, own, searches: has.contains(&tools::Group::Search) })
}

/// A session's 技能 (a 子对话's ticks; None: whatever its scene gets) and the 记忆本's groups when it writes it
/// (the main conversation; a 子对话 with 写记忆).
pub(crate) fn session_tools(c: &Connection, session: i64) -> Result<(Option<tools::Ticked>, Option<Vec<String>>), String> {
    let kind = super::super::talk::kind(c, session)?;
    let memo = || -> Result<Option<Vec<String>>, String> { Ok(Some(memory::groups(c)?.into_iter().map(|g| g.name).collect())) };
    match kind.as_str() {
        super::super::talk::MAIN => Ok((None, memo()?)),
        super::super::talk::SIDE => {
            let setup = super::super::library::setup(c, session)?;
            Ok((Some(setup.ticked()), if setup.memo_write { memo()? } else { None }))
        }
        _ => Ok((None, None)),
    }
}

/// A 临时会话 (the 小窗, 速记's 问柚子): no 委派 (its conclusion joins the main conversation, so only that one delegates).
pub(crate) fn is_temp(c: &Connection, session: i64) -> bool {
    super::super::talk::kind(c, session).is_ok_and(|k| k == super::super::talk::TEMP)
}

/// Nobody may be there to answer — 备份's automatic look, a 委派's own conversation — so no 问我.
pub(crate) fn unattended(prompt: &str, delegated: bool) -> bool {
    delegated || prompt.starts_with(super::super::assistants::janitor::backup::look::MARK)
}

/// The PDF 工具箱 for this question: a 知识库, or a PDF among its files; not a 定时任务's (read only, no files of its
/// own), but Worker's (read only too: the PDFs it was handed).
pub(crate) fn offers_pdf(read_only: bool, worker: bool, kb: bool, materials: &[skills::files::Material]) -> bool {
    (!read_only || worker) && (kb || materials.iter().any(|m| skills::files::ext_of(&m.name) == "pdf"))
}

/// What a draft's next question would be offered, as sending will put it together (context.rs measures with it): the
/// conversation's scene, 知识库 and 技能; the draft's own files aren't known yet.
pub(crate) fn draft_situation(app: &AppHandle, session_id: i64, cloud: bool) -> (tools::Scene, tools::Situation) {
    let st = app.state::<AppState>();
    let (scene, kb, (ticked, memo_groups), temp, loaded) = st
        .youzi
        .with_db(|c| {
            let scene = if janitor::is_chat(c, session_id)? { tools::Scene::Janitor } else if record::is_record(c, session_id)? { tools::Scene::Record } else { tools::Scene::Chat };
            let from = context::recent_from(c, session_id, "", None).unwrap_or(0);
            let loaded = super::bare_tail(c, session_id, from)
                .map(|(shown, _)| {
                    let mut recs = vec![];
                    for m in shown.into_iter().filter(|m| m.role == "assistant" && m.state != "streaming" && !m.content.trim().is_empty()) {
                        recs.extend(tools::load::records(c, m.id).unwrap_or_default());
                    }
                    tools::load::restored(recs)
                })
                .unwrap_or_default();
            Ok((scene, knowledge::tool_scope(c, session_id, cloud).ok().flatten(), session_tools(c, session_id).unwrap_or((None, None)), is_temp(c, session_id), loaded))
        })
        .unwrap_or((tools::Scene::Chat, None, (None, None), false, Default::default()));
    let text = kb.is_some() && st.youzi.with_db(|c| st.search.with_db(|s| Ok(skills::toolbox::of_engine(&skills::toolbox::editable(c, Some(s), &[], None, kb.as_ref()), "txt").next().is_some()))).unwrap_or(false);
    let ctx = skills::Ctx { files: false, kb: kb.is_some(), text, pdf: kb.is_some(), tables: kb.is_some(), docs: kb.is_some(), slides: kb.is_some() };
    (scene, tools::Situation { ctx, ticked, memo_groups, temp, loaded, ..Default::default() })
}

/// What one request streamed besides the shared buffer.
#[derive(Default)]
pub(super) struct Round {
    pub(super) calls: Vec<ToolCall>,
    pub(super) content: String,
    pub(super) reasoning: String,
    /// OpenRouter's reasoning blocks (go back with the calls).
    pub(super) details: Vec<serde_json::Value>,
}

/// Streams one request into the reply (later rounds continue after a blank line).
pub(super) async fn stream_round(app: &AppHandle, shared: &Shared, target: &Target, messages: Vec<Msg>, opts: Options, last: &mut Instant) -> (Result<(), String>, Round) {
    let mut r = Round::default();
    let on = |e: Event| {
        let mut b = shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        match e {
            Event::Reasoning(t) => {
                b.reasoning_started.get_or_insert_with(Instant::now);
                if r.reasoning.is_empty() && !b.reasoning.is_empty() {
                    b.reasoning.push_str("\n\n");
                    let _ = shared.channel.send(StreamEvent::Reasoning { text: "\n\n".into() });
                }
                r.reasoning.push_str(&t);
                b.reasoning.push_str(&t);
                let _ = shared.channel.send(StreamEvent::Reasoning { text: t });
            }
            Event::Content(t) => {
                b.close_reasoning();
                if r.content.is_empty() && !b.content.is_empty() {
                    b.content.push_str("\n\n");
                    let _ = shared.channel.send(StreamEvent::Content { text: "\n\n".into() });
                }
                r.content.push_str(&t);
                b.content.push_str(&t);
                let _ = shared.channel.send(StreamEvent::Content { text: t });
            }
            Event::ToolCalls(c) => r.calls = c,
            Event::ReasoningDetails(d) => r.details = d,
            Event::Usage { prompt, completion, .. } => b.usage = Some((prompt, completion)),
            Event::Finished(_) => {}
            Event::Queued(on) => {
                shared.queued.store(on, Ordering::SeqCst);
                let _ = shared.channel.send(StreamEvent::Queued { on });
                app.state::<AppState>().youzi.changed();
            }
        }
        if last.elapsed() >= CHECKPOINT {
            *last = Instant::now();
            let _ = app.state::<AppState>().youzi.with_db(|c| checkpoint(c, shared.reply_id, &b.content, &b.reasoning));
        }
    };
    let result = provider::stream(target.clone(), messages, opts, on).await;
    (result, r)
}

/// A call id where the server gave none (9 letters / digits: Mistral templates need that shape).
pub(super) fn call_id() -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut b = [0u8; 9];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| A[*x as usize % A.len()] as char).collect()
}

/// The system message without the lookup part, the earlier calls as text (no tools after all).
pub(super) fn without_lookups(messages: &mut Vec<Msg>, request: &Request) {
    context::calls_as_text(messages);
    if messages.first().is_some_and(|m| m.role == "system") && !request.data.is_empty() {
        let text = Request { data: String::new(), ..request.clone() }.system_text();
        if text.is_empty() {
            messages.remove(0);
        } else {
            messages[0].content = text;
        }
    }
}
