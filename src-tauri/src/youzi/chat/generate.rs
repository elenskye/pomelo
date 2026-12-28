//! The generation loop: answering with lookups, and `generate`, one reply from start to finish (rules: chat.rs).

use super::*;

/// Answers, looking things up for up to `data::MAX_ROUNDS` rounds (then the request must answer).
/// `used`: what `messages` take. Ok = completed.
#[allow(clippy::too_many_arguments)]
pub(super) async fn answer_with_lookups(host: &mut impl Host, tools: &[serde_json::Value], deferred: &[serde_json::Value], preloaded: &tools::load::Loaded, counter: &Counter, request: &Request, mut messages: Vec<Msg>, window: i64, mut used: i64) -> Result<(), String> {
    use tools::load;
    let mut active = tools.to_vec();
    let mut deferred = std::borrow::Cow::Borrowed(deferred);
    let (mut round, mut position, mut loading_rounds) = (0usize, 0usize, 0usize);
    if preloaded != &load::Loaded::default() {
        let call = ToolCall { id: load::PRELOAD_CALL.into(), name: load::TOOL.into(), arguments: serde_json::to_string(preloaded).unwrap() };
        host.record(position, 0, &call, Query { module: None, label: format!("加载工具 · {} 件", preloaded.names.len()), state: load::STATE.into(), result: String::new(), records: vec![] });
        position += 1;
    }
    let max_rounds = request.rounds.unwrap_or(data::MAX_ROUNDS);

    loop {
        // The request, its execution gates and its budget use the same snapshot.
        let writes: Vec<_> = active.iter().filter(|t| tools::effect(load::name(t)).is_some_and(|e| e != tools::Effect::Read)).cloned().collect();
        let (answer_now, offered) = match round {
            r if r < max_rounds => (false, active.clone()),
            r if r == max_rounds && !writes.is_empty() => (false, writes),
            _ => (true, active.clone()),
        };
        let names: Vec<&str> = offered.iter().map(load::name).collect();
        let can_ask = names.contains(&ask::TOOL);
        host.set_can_ask(can_ask);
        let cost = counter.count(&serde_json::to_string(&active).unwrap()).await + TOOLS_OVERHEAD;
        let mut sent = messages.clone();
        if answer_now {
            // After all tool results, on this request only.
            let reminder = "查的次数用完了，现在就回答，不要再调用工具。";
            sent.push(Msg::new("user", reminder));
            used += counter.count(reminder).await + context::PER_MESSAGE;
        }
        let opts = Options { max_tokens: Some(window - used - cost), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, search: false, tools: offered.clone(), no_calls: answer_now, one_off: false, single_attempt: false };
        let (result, r) = host.stream(sent, opts).await;
        if let Err(e) = result {
            if round == 0 && provider::rejected(&e) && r.content.is_empty() && r.reasoning.is_empty() {
                // the service doesn't take tools: say so, ask again without them
                host.record(position, 0, &ToolCall::default(), Query::unsupported());
                without_lookups(&mut messages, request);
                return host.stream(messages, Options { max_tokens: Some(window - used), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, ..Default::default() }).await.0;
            }
            return Err(e);
        }
        if r.calls.is_empty() || answer_now {
            return Ok(());
        }
        host.fold_usage();
        round += 1;
        // a call under an old name (a model that still writes one, tools/mod.rs `LEGACY`) runs as the tool it is now
        let calls: Vec<ToolCall> = r
            .calls
            .into_iter()
            .map(|c| if c.id.is_empty() { ToolCall { id: call_id(), ..c } } else { c })
            .map(|c| match tools::current_call(&c.name, &c.arguments).filter(|(n, _)| !names.contains(&c.name.as_str()) && (names.contains(&n.as_str()) || deferred.iter().any(|d| load::name(d) == n))) {
                Some((name, arguments)) => ToolCall { name, arguments, ..c },
                None => c,
            })
            .collect();
        let args: String = calls.iter().map(|c| format!("{}{}", c.name, c.arguments)).collect();
        used += counter.count(&r.content).await + counter.count(&args).await + context::PER_MESSAGE;
        messages.push(Msg { role: "assistant".into(), content: r.content, tool_calls: calls.clone(), reasoning: Some(r.reasoning), reasoning_details: r.details, ..Default::default() });
        let room = window - used - cost - context::reserve(window);
        let mut spent = 0;
        let mut only_asked = true;
        let mut only_loading = true;
        let mut next_cost = cost;
        // Collect newly loaded definitions for this batch without mutating `active` mid-batch.
        let mut pending_add: Vec<serde_json::Value> = vec![];
        for (i, call) in calls.iter().enumerate() {
            let budget = (room - spent - (next_cost - cost)) / (calls.len() - i) as i64 - context::PER_MESSAGE;
            let implicit = !names.contains(&call.name.as_str()) && names.contains(&load::TOOL) && deferred.iter().any(|d| load::name(d) == call.name);
            if (call.name == load::TOOL && names.contains(&load::TOOL)) || implicit {
                let asked = if implicit { Ok(vec![call.name.clone()]) } else { load::requested(&call.arguments) };
                let mut loaded = load::Loaded::default();
                let mut errors = vec![];
                match asked {
                    Ok(req_names) => for n in req_names {
                        if !deferred.iter().any(|d| load::name(d) == n) && !active.iter().any(|d| load::name(d) == n) {
                            errors.push(format!("没有 {n}，相近：{}", load::near(&n, &deferred)));
                            continue;
                        }
                        if let Some(d) = deferred.iter().find(|d| load::name(d) == n).filter(|_| !active.iter().any(|d| load::name(d) == n) && !pending_add.iter().any(|d| load::name(d) == n)) {
                            pending_add.push(d.clone());
                            let combined: Vec<&serde_json::Value> = active.iter().chain(&pending_add).collect();
                            let candidate = counter.count(&serde_json::to_string(&combined).unwrap()).await + TOOLS_OVERHEAD;
                            if window - used - candidate - context::reserve(window) < MIN_ROOM + 128 {
                                pending_add.pop();
                                errors.push(format!("{n} 放不下，请少加载几件。"));
                                continue;
                            }
                            next_cost = candidate;
                        }
                        if !loaded.names.contains(&n) {
                            loaded.names.push(n);
                        }
                    },
                    Err(e) => errors.push(e),
                }
                let mut text = if loaded.names.is_empty() { String::new() } else if implicit { "这个工具刚加载，照它的参数重新调用。".into() } else { format!("已加载：{}", loaded.names.join("、")) };
                if !errors.is_empty() {
                    text = [text, errors.join("\n")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
                }
                if !loaded.names.is_empty() {
                    let saved = ToolCall { name: load::TOOL.into(), arguments: serde_json::to_string(&loaded).unwrap(), ..call.clone() };
                    host.record(position, round, &saved, Query { module: None, label: format!("加载工具 · {} 件", loaded.names.len()), state: load::STATE.into(), result: text.clone(), records: vec![] });
                } else {
                    host.record(position, round, call, Query { module: None, label: "加载工具 · 没成".into(), state: "failed".into(), result: text.clone(), records: vec![] });
                }
                position += 1;
                let c = counter.count(&text).await + context::PER_MESSAGE;
                used += c;
                spent += c;
                messages.push(Msg::tool(&call.id, &text));
                continue;
            }
            only_loading = false;
            let mut answer = if budget < 64 {
                data::Answer::failed("放不下更多查到的内容了", "上下文放不下更多查到的内容了，请根据已经查到的回答。")
            } else if !names.contains(&call.name.as_str()) {
                data::Answer::failed("不能再查了", "已经查了好几轮，不能再查了，请根据已经查到的回答。")
            // Media selectors go through data::run for the original module-specific refusal.
            } else if let Some(text) = tools::outside(&call.name, &call.arguments, &offered).filter(|_| call.name != data::MEDIA_TOOL) {
                // a merged tool asked for what this reply doesn't have (a skill that is off)
                data::Answer::failed("这次没有", text)
            } else if let Some(text) = tools::missing(&call.name, &call.arguments, can_ask) {
                // a 自己做 / 提议 call without what it needs: not run; the model asks
                data::Answer { module: None, label: "缺信息".into(), state: MISSING, text, records: vec![] }
            } else {
                host.lookup(call, budget).await
            };
            if call.name == "ppt_create" && answer.state == "ok" && !deferred.iter().any(|d| load::name(d) == "ppt_read") {
                let (extra, on_demand) = host.deck_tools();
                if on_demand && !extra.is_empty() {
                    answer.text.push_str(&format!("\n这份草稿还能用以下工具，按名加载\n{}", load::directory(&extra)));
                    deferred.to_mut().extend(extra);
                } else {
                    pending_add.extend(extra.into_iter().filter(|d| !active.iter().any(|a| load::name(a) == load::name(d))));
                }
            }
            // saved before anything else awaits: a reply stopped by 插话 right after a call
            // (a memo written) still shows what it did
            host.record(position, round, call, Query::of(&answer));
            position += 1;
            let c = counter.count(&answer.text).await + context::PER_MESSAGE;
            used += c;
            spent += c;
            only_asked &= (call.name == ask::TOOL && answer.state == "ok") || answer.state == MISSING;
            messages.push(Msg::tool(&call.id, &answer.text));
        }
        active.extend(pending_add);
        // a round spent asking me (or told to ask) takes nothing from its lookups
        if only_asked || only_loading {
            round -= 1;
        }
        if only_loading {
            loading_rounds += 1;
            if loading_rounds >= 3 {
                messages.push(Msg::new("user", "请根据已有信息直接回答，不再加载工具。"));
                used += context::estimate("请根据已有信息直接回答，不再加载工具。") + context::PER_MESSAGE;
                round = max_rounds + 1;
            }
        } else {
            loading_rounds = 0;
        }
        // a source taken out, or closed to cloud models, during the round: what was found in it doesn't go
        for (id, text) in host.withdraw() {
            if let Some(m) = messages.iter_mut().rev().find(|m| m.tool_call_id.as_deref() == Some(id.as_str())) {
                m.content = text.into();
            }
        }
        // images looked at: a user message after the results (tool results carry text only)
        let images = host.take_images();
        if !images.is_empty() {
            let n = images.len() as i64;
            messages.push(Msg { role: "user".into(), content: format!("（这是刚才看的 {n} 张图片）"), images, ..Default::default() });
            used += n * IMAGE_TOKENS + context::PER_MESSAGE;
            spent += n * IMAGE_TOKENS;
        }
        if room - spent - (next_cost - cost) < MIN_ROOM {
            round = max_rounds + 1;
        }
    }
}

pub(super) async fn generate(app: AppHandle, shared: Arc<Shared>, route: Route, mut request: Request) {
    // 思考 and 思考强度 are the profile's, whatever the conversation kept
    request.thinking = route.level.thinking();
    request.effort = route.level.effort();
    let window = context::window(&route).await;
    {
        let mut b = shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        b.window = Some(window);
    }
    // 年度总结: the year read whole (or month by month) instead of answering with lookups
    if let Some(year) = request.yearly.clone() {
        let _ = app.state::<AppState>().youzi.with_db(|c| super::super::yearly::mark_year(c, shared.run_id, &year));
        let result = match access_for(&app, &route) {
            Some((access, today)) => {
                let mut sink = YearSink { app: &app, shared: &shared, target: route.target.clone(), last: Instant::now() };
                super::super::yearly::compose(&mut sink, &route.target, (&route.model, &route.name), window, request.thinking, request.effort.as_deref(), &access, &year, &today, &request.system, &request.prompt).await
            }
            None => Err("读不到柚儿园的数据。".to_string()),
        };
        return match result {
            Ok(()) => finalize(&app, &shared, "completed", None),
            Err(e) => finalize(&app, &shared, "failed", Some(e)),
        };
    }
    let counter = Counter::for_target(&route.target);
    let question = request.prompt.clone(); // before the page joins it
    // the main conversation: what this question recalls from long ago (recall.rs) and its memories go after it,
    // not into the history, so the cached prefix holds
    if let Some(from) = request.main_from.filter(|_| !memory::is_greeting(&question)) {
        let q = super::super::recall::query_text(&question, &request.history);
        let (found, note) = match super::super::recall::find(&app, &q, from).await {
            Ok(f) => (f, None),
            Err(e) => (vec![], Some(e)),
        };
        // the archive memos for it (memory.rs); the pinned ones are in the system message
        let memos = memory::find_archive(&app, &q, memory::LIMIT).await.unwrap_or_default();
        let _ = app.state::<AppState>().youzi.with_db(|c| {
            super::super::recall::record(c, shared.run_id, &found, note.as_deref())?;
            memory::record_used(c, shared.run_id, &memos)
        });
        if !found.is_empty() || note.is_some() || !memos.is_empty() {
            let _ = shared.channel.send(StreamEvent::Recalled { list: found.clone(), note: note.clone(), memories: memos.clone() });
        }
        // 用到: which pinned memos this sentence matches (in the background)
        tauri::async_runtime::spawn(memory::track_uses(app.clone(), question.clone()));
        let aside: Vec<String> = [memory::archive_block(&memos), super::super::recall::block(&found)].into_iter().filter(|x| !x.is_empty()).collect();
        if !aside.is_empty() {
            request.prompt = format!("{}\n\n{}", request.prompt, aside.join("\n\n"));
        }
    } else if request.archive {
        // a 子对话 with 读记忆: its archive memos too (nothing recalled)
        let q = super::super::recall::query_text(&question, &request.history);
        let memos = memory::find_archive(&app, &q, memory::LIMIT).await.unwrap_or_default();
        let _ = app.state::<AppState>().youzi.with_db(|c| memory::record_used(c, shared.run_id, &memos));
        if !memos.is_empty() {
            let _ = shared.channel.send(StreamEvent::Recalled { list: vec![], note: None, memories: memos.clone() });
            request.prompt = format!("{}\n\n{}", request.prompt, memory::archive_block(&memos));
        }
        tauri::async_runtime::spawn(memory::track_uses(app.clone(), question.clone()));
    }
    // Rater 复盘 · 记录: its task and table go with 柚子's instructions; its tool with the lookups
    let rec = app.state::<AppState>().youzi.with_db(|c| {
        let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
        Ok(record::is_record(c, session)?.then_some(session))
    });
    let rec = match rec.and_then(|s| s.map(|s| record::system_now(&app.state::<AppState>(), s).map(|t| (s, t))).transpose()) {
        Ok(r) => r,
        Err(e) => return finalize(&app, &shared, "failed", Some(e)),
    };
    if let Some((_, task)) = &rec {
        request.system = [request.system.as_str(), task.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
    }
    // DevJanitor's conversation: its SKILL and the scan's situation, more rounds to look a folder at a time
    // a 委派's own conversation: DevJanitor's as its page's, Worker's with its own tools
    let delegated = app.state::<AppState>().youzi.with_db(|c| Ok(super::super::delegate::agent_of(c, shared.session_id))).ok().flatten();
    let worker = delegated.as_deref() == Some("worker");
    let jan = delegated.as_deref() == Some("janitor")
        || app.state::<AppState>().youzi.with_db(|c| {
            let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
            janitor::is_chat(c, session)
        }).unwrap_or(false);
    if jan {
        let task = janitor::system(&app.state::<AppState>(), &app.state::<super::super::assistants::janitor::Janitor>());
        request.system = [request.system.as_str(), task.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
        request.rounds = Some(janitor::ROUNDS);
    }
    // passages found for the question just now, of a source taken out or closed to cloud models since: left out
    let cloud = route.model.starts_with("cloud:");
    let _ = app.state::<AppState>().youzi.with_db(|c| {
        request.sources.retain(|s| s.kb.as_ref().is_none_or(|k| knowledge::there_now(c, k.source).ok().flatten().is_some_and(|s| s.cloud || !cloud)));
        Ok(())
    });
    // 读文件: the question's files; 查知识库: the conversation's libraries under this model's rules
    let materials = skills::files::materials(&request.sources);
    let media = skills::files::media(&request.sources);
    let kb = if worker { None } else { app
        .state::<AppState>()
        .youzi
        .with_db(|c| {
            let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
            knowledge::tool_scope(c, session, cloud)
        })
        .ok()
        .flatten() };
    // the toolboxes (Excel, Word, PDF, text): the files with an original (attachments from disk, an older question's
    // file) and the 知识库's
    let editable = {
        let st = app.state::<AppState>();
        st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable(c, Some(s), &request.sources, request.edit.as_ref(), kb.as_ref()))).unwrap_or_else(|_| skills::toolbox::editable(c, None, &request.sources, request.edit.as_ref(), None)))).unwrap_or_default()
    };
    let has = |engine: &str| skills::toolbox::of_engine(&editable, engine).next().is_some();
    let ctx = skills::Ctx { files: !materials.is_empty(), kb: kb.is_some(), text: has("txt"), pdf: offers_pdf(request.read_only, worker, kb.is_some(), &materials), tables: kb.is_some() || materials.iter().any(|m| super::super::office::is_table(&skills::files::ext_of(&m.name))), docs: kb.is_some() || has("word") || materials.iter().any(|m| super::super::office::is_doc(&skills::files::ext_of(&m.name))), slides: kb.is_some() || has("ppt") };
    // earlier lookups go with their questions only where this model may still see them
    let scene = if jan { tools::Scene::Janitor } else if worker { tools::Scene::Worker } else if rec.is_some() { tools::Scene::Record } else if request.read_only { tools::Scene::Scheduled } else { tools::Scene::Chat };
    // 问我 not in 备份's automatic look (nobody may be there to answer)
    // the 记忆本 is written in the main conversation and a 子对话 with 写记忆; a 子对话 has the 技能 it ticked
    // a 委派's own conversation has nobody to answer 问我 either; a 临时会话 doesn't delegate
    let ((ticked, memo_groups), temp) = app.state::<AppState>().youzi.with_db(|c| Ok((session_tools(c, shared.session_id)?, is_temp(c, shared.session_id)))).unwrap_or(((None, None), false));
    let recording = |m: &skills::files::Material| files::is_recording(&skills::files::ext_of(&m.name));
    let attachment_engines: Vec<String> = ["pdf", "word", "excel", "ppt", "txt", "image", "audio", "subtitles"]
        .into_iter()
        .filter(|e| match *e {
            "pdf" => materials.iter().any(|m| skills::files::ext_of(&m.name) == "pdf"),
            "word" => materials.iter().any(|m| super::super::office::is_doc(&skills::files::ext_of(&m.name))),
            "excel" => materials.iter().any(|m| super::super::office::is_table(&skills::files::ext_of(&m.name))),
            "ppt" => materials.iter().any(|m| super::super::office::is_slides(&skills::files::ext_of(&m.name))),
            "txt" => has("txt") && materials.iter().any(|m| super::super::drafts::fits_text(&m.name)),
            "image" => media.iter().any(|m| !recording(m)),
            // (its subtitles too: audio_read and audio_find read a .vtt or .srt)
            "audio" => media.iter().any(recording),
            "subtitles" => materials.iter().any(|m| files::is_subtitles(&skills::files::ext_of(&m.name))),
            _ => false,
        })
        .map(String::from)
        .collect();
    let page = request.page.as_ref().and_then(|p| p.module.clone());
    let loaded = tools::load::restored(request.loads.iter().map(|(_, r)| r.clone()));
    let situation = tools::Situation { ctx, unattended: unattended(&request.prompt, delegated.is_some()), memo_groups, ticked, temp, page, attachment_engines, loaded };
    // 柚子's greeting: no tools nor how to look things up (12-06 正式版: 26K of them, and Flash Max wrote a reply to a
    // conversation it made up)
    let mut lookup = match access_for(&app, &route).filter(|_| !memory::is_greeting(&question)) {
        Some((access, today)) => {
            if jan {
                request.with_page(|_| false);
            } else {
                // a file of the 知识库: while its source is still there and open to this model
                let open = |id: i64| app.state::<AppState>().youzi.with_db(|c| Ok(knowledge::there_now(c, id)?.is_some_and(|s| s.cloud || !cloud))).unwrap_or(false);
                request.with_lookups(|q| data::kb_sources(q).map_or_else(|| access.may_send(q), |ids| ids.into_iter().all(open)));
                request.with_page(|q| access.may_send(q));
            }
            lookup_plan(&app, access, today, &counter, scene, &situation).await
        }
        None => {
            request.looked.clear();
            request.with_page(|_| false);
            None
        }
    };
    // the earlier replies' cards still pending: listed with their 编号 (their items can be replaced)
    let mut cards = vec![];
    let mut pending_cards_text = String::new();
    if let (Some(l), false) = (&mut lookup, request.read_only) {
        let listed = app.state::<AppState>().youzi.with_db(|c| {
            let runs = earlier_runs(c, shared.run_id)?;
            let text = act::card::pending_text(c, &runs, |m| l.access.allows(m))?;
            Ok((runs, text))
        });
        if let Ok((runs, text)) = listed {
            if !text.is_empty() {
                l.writing = [l.writing.as_str(), text.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
                pending_cards_text = text;
            }
            cards = runs;
        }
    }
    if let Some(l) = &mut lookup {
        let st = app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let images = if route.model.starts_with("cloud:") && l.reads_files { st.youzi.with_db(|c| Ok(skills::files::images_note(c, &dir, &materials))).unwrap_or_default() } else { String::new() };
        let attach_notes = |l: &mut Lookup, images: &str| {
            let all = [l.tools.clone(), l.deferred.clone()].concat();
            let files = skills::toolbox::files_note(&all, &editable, images);
            l.skilled = [l.skilled.as_str(), files.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        };
        attach_notes(l, &images);
        request.data = l.instructions();
        // the definitions and room for results come first; a question that only fits without them goes without
        match context::select(&Sizes::of(&request, &counter).await, window - l.kept(window)) {
            Some(sel) if sel.dropped > 0 && request.loads.iter().any(|(i, _)| *i < sel.dropped) => {
                // History dropped older load records: rebuild the plan without them.
                let mut s2 = situation.clone();
                s2.loaded = tools::load::restored(request.loads.iter().filter(|(i, _)| *i >= sel.dropped).map(|(_, r)| r.clone()));
                if let Some(mut l2) = lookup_plan(&app, l.access.clone(), l.today.clone(), &counter, scene, &s2).await {
                    if !pending_cards_text.is_empty() {
                        l2.writing = [l2.writing.as_str(), pending_cards_text.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
                    }
                    attach_notes(&mut l2, &images);
                    request.data = l2.instructions();
                    *l = l2;
                }
            }
            Some(_) => {}
            None => {
                request.data.clear();
                lookup = None;
            }
        }
    }
    let kept = lookup.as_ref().map_or(0, |l| l.kept(window));
    let reads_files = lookup.as_ref().is_some_and(|l| l.reads_files);
    let (mut messages, max_tokens, read, sent) = match compose(&app, &shared, &route, &request, window - kept, reads_files).await {
        Ok(x) => x,
        Err(e) => return finalize(&app, &shared, "failed", Some(e)),
    };
    // passages sent with the question are [1]…; material read in segments went as notes instead
    let sources = if read { Sources::default() } else { Sources::of_material(sent.as_deref().unwrap_or(&request.sources)) };
    publish(&app, &shared, &sources, 0);
    let result = match lookup {
        Some(l) if !read => {
            let place = super::super::fileundo::Place::of(&app);
            let can_ask = matches!(scene, tools::Scene::Chat | tools::Scene::Record) && !situation.unattended;
            let attended = !situation.unattended && scene != tools::Scene::Scheduled;
            let given = l.tools.iter().chain(&l.deferred).map(|d| tools::load::name(d).to_string()).collect();
            let mine = app.state::<AppState>().youzi.with_db(|c| Ok(tools::mine_in_use(c, scene, &situation))).unwrap_or_default();
            let mut host = AppHost { scene, situation: &situation, app: &app, shared: &shared, target: route.target.clone(), last: Instant::now(), access: l.access, today: l.today, sources, question: question.clone(), materials, media, kb: Kb::new(kb, shared.session_id, cloud), editable, place, can_ask, attended, given, mine, images: vec![], looked: 0, cards, record: rec.map(|(s, _)| s), reads_only: worker };
            answer_with_lookups(&mut host, &l.tools, &l.deferred, &l.preloaded, &counter, &request, messages, window, window - kept - max_tokens).await
        }
        _ => {
            without_lookups(&mut messages, &request);
            let opts = Options { max_tokens: Some(max_tokens + kept), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, ..Default::default() };
            stream_round(&app, &shared, &route.target, messages, opts, &mut Instant::now()).await.0
        }
    };
    match result {
        Ok(()) => finalize(&app, &shared, "completed", None),
        Err(e) => finalize(&app, &shared, "failed", Some(e)),
    }
}

/// 年度总结 into the run's reply: progress as reading, months as notes, the year streamed.
pub(super) struct YearSink<'a> {
    app: &'a AppHandle,
    shared: &'a Shared,
    target: Target,
    last: Instant,
}

impl super::super::yearly::Sink for YearSink<'_> {
    fn with_pomelo<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.app.state::<AppState>().with_db(|c| f(c))
    }
    fn with_youzi<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.app.state::<AppState>().youzi.with_db(|c| f(c))
    }
    fn progress(&self, at: Option<(usize, usize, String)>) {
        let (current, total, label) = at.clone().unwrap_or((0, 0, String::new()));
        *self.shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = at.map(|(current, total, label)| Reading { current, total, label });
        let _ = self.shared.channel.send(StreamEvent::Reading { current, total, label });
    }
    fn month(&self, month: &str, content: &str) {
        let _ = self.with_youzi(|c| super::super::yearly::record(c, self.shared.run_id, month, content));
        let _ = self.shared.channel.send(StreamEvent::Note { label: super::super::data::month_label(month), content: content.to_string() });
    }
    fn asked(&self, usage: Option<(i64, i64)>) {
        if let Some((p, c)) = usage {
            let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
            b.extra = (b.extra.0 + p, b.extra.1 + c);
        }
    }
    fn say(&self, text: &str) {
        let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        let piece = if b.content.is_empty() { text.to_string() } else { format!("\n\n{text}") };
        b.content.push_str(&piece);
        let _ = self.shared.channel.send(StreamEvent::Content { text: piece });
    }
    async fn article(&mut self, messages: Vec<Msg>, opts: Options) -> Result<String, String> {
        let start = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner()).content.len();
        stream_round(self.app, self.shared, &self.target, messages, opts, &mut self.last).await.0?;
        let b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        Ok(b.content.get(start..).unwrap_or("").trim().to_string())
    }
    fn run_id(&self) -> Option<i64> {
        Some(self.shared.run_id)
    }
}
