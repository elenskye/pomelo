//! What a reply is sent: the request composed into messages, its material's pages and images (rules: chat.rs).

use super::*;

/// The messages for the reply and its cap: the question with its material when that fits;
/// otherwise, with 读文件 offered (`reads_files`), the files' outline and the segments picked for the
/// question (the material sent: the last value); else notes from reading the material in segments.
pub(super) async fn compose(app: &AppHandle, shared: &Shared, route: &Route, request: &Request, window: i64, reads_files: bool) -> Result<(Vec<provider::Msg>, i64, bool, Option<Vec<reading::Source>>), String> {
    let counter = Counter::for_target(&route.target);
    let sizes = Sizes::of(request, &counter).await;
    let plain = context::fit(request, &sizes, window)?; // the question itself must fit
    if request.sources.is_empty() {
        return Ok((plain.0, plain.1, false, None));
    }
    // images go to cloud models only; the text says which (the mock model says it can't see them)
    let vision = route.model.starts_with("cloud:");
    let sources: Vec<reading::Source> = request
        .sources
        .iter()
        .cloned()
        .map(|mut s| {
            if s.kind == reading::Kind::Image {
                s.content = (if vision { IMAGE_SENT } else { IMAGE_NOT_SEEN }).into();
            }
            s
        })
        .collect();
    let mut images = if vision { load_images(app, &sources).await? } else { vec![] };
    let mut sources = sources;
    if vision {
        with_pages(app, &mut sources, &mut images).await;
    }
    let image_cost = images.len() as i64 * IMAGE_TOKENS;
    let attach = |mut msgs: Vec<Msg>| {
        if let Some(m) = msgs.iter_mut().rev().find(|m| m.role == "user") {
            m.images = images.clone();
        }
        msgs
    };
    let with = |prompt: i64| Sizes { prompt: prompt + image_cost, ..sizes.clone() };
    let full = reading::prompt(&request.prompt, &sources);
    if let Some(sel) = context::select(&with(counter.count(&full).await), window) {
        return Ok((attach(request.messages_with(sel.dropped, &full)), sel.max_tokens, false, None));
    }
    // 读文件: the outline and the picked segments (smaller until they fit), the rest read with the tool
    if reads_files && sources.iter().any(|s| s.kind == reading::Kind::Attachment) {
        let st = app.state::<AppState>();
        let kept: Vec<reading::Source> = sources.iter().filter(|s| s.kind != reading::Kind::Attachment).cloned().collect();
        let mut budget = window / 2;
        while budget >= 400 {
            let (directory, picked) = st.youzi.with_db(|c| skills::files::excerpts(c, &request.prompt, &sources, budget))?;
            let mut sent = kept.clone();
            sent.extend(picked);
            let prompt = reading::prompt(&skills::files::long_prompt(&request.prompt, &directory), &sent);
            if let Some(sel) = context::select(&with(counter.count(&prompt).await), window) {
                return Ok((attach(request.messages_with(sel.dropped, &prompt)), sel.max_tokens, false, Some(sent)));
            }
            budget /= 2;
        }
    }
    let (pictures, sources): (Vec<reading::Source>, Vec<reading::Source>) = sources.into_iter().partition(|s| matches!(s.kind, reading::Kind::Image | reading::Kind::Recording));
    let pictures = if pictures.is_empty() { String::new() } else { format!("\n\n{}", reading::prompt("", &pictures).trim()) };
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| c.execute("UPDATE runs SET kind = 'reading' WHERE id = ?1 AND state = 'running'", [shared.run_id]).map(|_| ()).map_err(err))?;
    let artifacts_of = |label: &str, content: &str| {
        let _ = shared.channel.send(StreamEvent::Note { label: label.to_string(), content: content.to_string() });
    };
    let reader = Reader {
        target: &route.target,
        counter: &counter,
        window,
        instructions: &request.system,
        progress: &|current, total, label: String| {
            *shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = Some(Reading { current, total, label: label.clone() });
            let _ = shared.channel.send(StreamEvent::Reading { current, total, label });
        },
        note: &|artifact, ordinal, label, content| {
            if artifact > 0 {
                let _ = app.state::<AppState>().youzi.with_db(|c| reading::save_note(c, shared.run_id, artifact, ordinal, content));
            }
            artifacts_of(label, content);
        },
        usage: Default::default(),
        thinking: request.thinking,
        tasks: st.youzi.with_db(|c| Ok(reading::tasks(c)))?,
    };
    let kinds = reading::kinds(&sources);
    let earlier = reading::earlier_names(&sources);
    let mut material = reader.read(&request.prompt, &sources).await?;
    let picked = loop {
        let notes = material.join("\n\n");
        let prompt = format!("{}{pictures}", reading::notes_prompt(&request.prompt, &notes, &kinds, &earlier));
        if let Some(sel) = context::select(&with(counter.count(&prompt).await), window) {
            break (attach(request.messages_with(sel.dropped, &prompt)), sel.max_tokens);
        }
        let before = counter.count(&notes).await;
        material = reader.compress(&request.prompt, &material).await?;
        if counter.count(&material.join("\n\n")).await >= before {
            return Err("阅读要点仍太长，无法放进当前上下文。已读要点已保存，请缩短问题或指令，或切换上下文更大的模型后重试。".into());
        }
    };
    let used = *reader.usage.lock().unwrap_or_else(|e| e.into_inner());
    shared.buf.lock().unwrap_or_else(|e| e.into_inner()).extra = used;
    *shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = shared.channel.send(StreamEvent::Reading { current: 0, total: 0, label: String::new() });
    Ok((picked.0, picked.1, true, None))
}

/// 知识库 passages of a PDF bring their page (knowledge.rs `plan_shots`), numbered after the question's own images.
pub(super) async fn with_pages(app: &AppHandle, sources: &mut [reading::Source], images: &mut Vec<Image>) {
    let kb: Vec<(usize, (i64, String, String))> =
        sources.iter().enumerate().filter_map(|(i, s)| s.kb.as_ref().filter(|_| s.kind == reading::Kind::Knowledge).map(|k| (i, (k.source, k.path.clone(), s.label.clone())))).collect();
    if kb.is_empty() {
        return;
    }
    let (marks, pages) = knowledge::page_images(app, kb.iter().map(|(_, p)| p.clone()).collect(), knowledge::MAX_PAGE_IMAGES).await;
    let base = images.len();
    for ((i, _), m) in kb.iter().zip(marks) {
        if let Some(k) = m {
            sources[*i].content.push_str(&page_note(base + k + 1));
        }
    }
    images.extend(pages);
}

/// What a passage says when its page goes along (the `n`th image of the message).
pub(super) fn page_note(n: usize) -> String {
    format!("
（这一页的页图随这条消息附上：第 {n} 张图）")
}

pub(super) const IMAGE_SENT: &str = "（图片随这条消息附上）";
pub(super) const IMAGE_NOT_SEEN: &str = "（现在的模型看不了图片：只知道附了这张图，看不到内容。请在回答开头说明这一点。）";
/// What an image takes in the window (a 1568-px image is about this many tokens).
pub(super) const IMAGE_TOKENS: i64 = 1600;
/// Images sent with one question at most (the latest).
pub(super) const MAX_IMAGES: usize = 8;

/// The question's images as sent (shrunk; the latest `MAX_IMAGES`).
pub(super) async fn load_images(app: &AppHandle, sources: &[reading::Source]) -> Result<Vec<provider::Image>, String> {
    let st = app.state::<AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    let ids: Vec<i64> = sources.iter().filter(|s| s.kind == reading::Kind::Image).map(|s| s.artifact).collect();
    let skip = ids.len().saturating_sub(MAX_IMAGES);
    let mut found = vec![];
    for id in &ids[skip..] {
        let (path, media) = st.youzi.with_db(|c| Ok((files::path_of(c, &dir, *id)?, files::media_of(c, *id)?)))?;
        found.push((path, media));
    }
    let tmp = std::env::temp_dir().join("pomelo-youzi-images");
    tauri::async_runtime::spawn_blocking(move || {
        found.iter().map(|(p, m)| super::super::office::image_for_model(p, m, &tmp).map(|(media_type, data)| provider::Image { media_type, data })).collect::<Result<Vec<_>, String>>()
    })
    .await
    .map_err(|e| e.to_string())?
}
