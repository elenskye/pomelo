//! Pub2MD step 2: 原页图 (a page at a time) and the cut into chunks (rules: job.rs).

use super::*;

/// 原页图: a page at a time, each saved as it's drawn; pages already there (a stop, 继续) aren't drawn again.
pub async fn render(report: &Report, folder: &Path, job: &Job, cancel: &Cancel) -> Result<usize, String> {
    let data = match job.kind {
        Some(Kind::Images) => {
            let packed = work_dir(folder).join("input.pdf");
            match std::fs::read(&packed) {
                Ok(d) => d,
                Err(_) => {
                    let paths: Vec<PathBuf> = job.sources.iter().map(PathBuf::from).collect();
                    tauri::async_runtime::spawn_blocking(move || pdf::images_to_pdf(&paths)).await.map_err(|e| e.to_string())??
                }
            }
        }
        _ => std::fs::read(job.sources.first().ok_or("没有原文件")?).map_err(|_| "找不到原来的 PDF".to_string())?,
    };
    let (dir, r, c) = (work_dir(folder).join("pages"), report.clone(), cancel.clone());
    tauri::async_runtime::spawn_blocking(move || pdf::render_pages(&data, &dir, PAGE_SIDE, &c, &|n, total| r.step(&format!("画原页图 {n}/{total}…")))).await.map_err(|e| e.to_string())?
}

/// One request; the reply and whether it hit its length.
/// A reply's room plus its thinking. A model told to think 中 or 高 (the Supervisor's default) may think
/// far longer than chat's room before it answers, and a cut-off JSON answer is lost; the service caps
/// it at the model's own limit, and only what's used is paid.
pub(super) fn reply_room(route: &Route, need: i64, level: &Level) -> i64 {
    let word = match &route.target {
        Target::Cloud { model, .. } => model.effort(level.effort().as_deref()),
        _ => level.effort(),
    };
    let think = match word.as_deref() {
        // an always-thinking model on 不思考: its own level
        None if !level.thinking() => if route.think == crate::youzi::cloud::Think::Always { 8_192 } else { 0 },
        None | Some("minimal" | "low") => 8_192,
        Some("medium") => 16_384,
        Some("high") => 32_768,
        Some(_) => 65_536,
    };
    if route.think.thinks(level.thinking()) { need + think } else { need }
}

pub(super) async fn ask(route: &Route, level: &Level, system: String, user: String, images: Vec<Image>, max: i64) -> Result<(String, bool), String> {
    let mut msg = Msg::new("user", &user);
    msg.images = images;
    let (mut out, mut finish) = (String::new(), String::new());
    // each chunk's request is its own: no cache to write
    let opts = Options { max_tokens: Some(max), thinking: Some(level.thinking()), effort: level.effort(), one_off: true, room_fixed: true, ..Default::default() };
    provider::stream(route.target.clone(), vec![Msg::new("system", &system), msg], opts, |e| match e {
        Event::Content(t) => out.push_str(&t),
        Event::Finished(r) => finish = r,
        #[cfg(test)]
        Event::Usage { prompt, completion, .. } => tests::used(&route.name, prompt, completion),
        _ => {}
    })
    .await?;
    if finish == "length" {
        return Ok((out, true));
    }
    crate::youzi::provider::check_finish(&finish)?;
    Ok((out, false))
}

/// A Supervisor request. When Alibaba's content check turns it down (Qwen through OpenRouter or Aliyun, on
/// news of wars, history with racism in it), the backup model answers it once instead, at the Worker's
/// level. The flag: the backup answered.
pub(super) async fn ask_sup(m: &Models, level: &Level, system: String, user: String, images: Vec<Image>, need: i64) -> Result<(String, bool, bool), String> {
    match ask(&m.sup, level, system.clone(), user.clone(), images.clone(), reply_room(&m.sup, need, level)).await {
        Err(e) if e == provider::failure::INSPECTED && m.backup_for(&m.sup).is_some() => {
            let b = m.backup_for(&m.sup).unwrap();
            ask(b, &m.wl, system, user, images, reply_room(b, need, &m.wl)).await.map(|(t, cut)| (t, cut, true))
        }
        r => r.map(|(t, cut)| (t, cut, false)),
    }
}

/// For the log: a step the backup model did (`what`: 审定切块, 定术语表…).
pub(super) fn by_backup(what: &str, m: &Models) -> String {
    format!("{what}被阿里云的内容审核拦下，改用备用模型 {}", m.backup.as_ref().map_or("", |b| b.name.as_str()))
}

/// The draft, reviewed by the Supervisor when the text (or its outline) fits its window.
pub async fn plan(report: &Report, folder: &Path, job: &mut Job, blocks: &[Block], m: &Models) -> Result<(), String> {
    let (worker, sup, level) = (&m.worker, &m.sup, &m.sl);
    let parts = mmd::parts(blocks);
    let budget = Budget::for_window(worker.window, TARGET);
    let draft = chunk::draft(blocks, &parts, budget);
    let room = sup.window * 6 / 10 - 4000;
    let full = chunk::outline(blocks, &parts, &draft, true);
    let shown = if context::estimate(&full) <= room {
        Some((full, true))
    } else {
        let short = chunk::outline(blocks, &parts, &draft, false);
        (context::estimate(&short) <= room).then_some((short, false))
    };
    let mut chunks = draft.clone();
    match shown {
        None => event(job, "全文太长，Supervisor 的模型放不下，照程序的草案切"),
        Some((outline, full)) => {
            report.step("Supervisor 审定切块…");
            job.supervisor_requests += 1;
            report.counts(job);
            let asked = ask_sup(m, level, prompts::plan_system(&m.parts.plan, budget.target, budget.max), prompts::plan_message(&job.name, job.pages, &outline, full), vec![], 1500 + 150 * draft.len() as i64).await;
            if let Ok((_, _, true)) = asked {
                job.supervisor_requests += 1;
                event(job, by_backup("审定切块", m));
            }
            match asked.map(|(reply, cut, _)| (reply, cut)) {
                Ok((reply, _)) => match chunk::json_in(&reply).and_then(|v| serde_json::from_value::<Plan>(v).ok()).filter(|p| !p.chunks.is_empty()) {
                    Some(p) => {
                        let (c, said) = chunk::apply(blocks, &parts, &p, budget);
                        chunks = c;
                        job.plan_notes = said;
                        job.articles = p.articles.into_iter().filter(|a| a.article >= 1 && !a.title.trim().is_empty()).collect();
                        event(job, "Supervisor 审定了切块");
                    }
                    None => event(job, "Supervisor 的回答读不懂，照程序的草案切"),
                },
                Err(e) => event(job, format!("Supervisor 审定没成功（{e}），照程序的草案切")),
            }
        }
    }
    job.chunks = chunks.into_iter().map(|c| new_chunk(job, blocks, c)).collect();
    // a text file isn't cleaned: its chunks are taken as they are
    if job.kind == Some(Kind::Text) {
        std::fs::create_dir_all(work_dir(folder).join("chunks")).map_err(|e| format!("没能写中间结果：{e}"))?;
        for cj in job.chunks.iter_mut() {
            std::fs::write(chunk_file(folder, cj.chunk.start, "out"), chunk::source_text(blocks, &cj.chunk, false)).map_err(|e| format!("没能写中间结果：{e}"))?;
            (cj.state, cj.reviewed) = (State::Done, true);
        }
    }
    job.planned = true;
    event(job, format!("切成 {} 块", job.chunks.len()));
    report.counts(job);
    save(folder, job)
}

/// A chunk as planned (or split): not translated when its part is skipped (前置信息: its title is).
pub(super) fn new_chunk(job: &Job, blocks: &[Block], c: Chunk) -> ChunkJob {
    let skipped = job.steps == Steps::Translate && c.part != Part::Front && job.skip.contains(&c.part);
    ChunkJob { pages: chunk::pages(blocks, &c), tokens: chunk::tokens(blocks, c.start, c.end), tr: if skipped { State::Skipped } else { State::Pending }, chunk: c, ..Default::default() }
}
