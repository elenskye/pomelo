//! Pub2MD steps 3 and 4: each chunk's 整理 → (精修) → 翻译 → (精修) with the Supervisor on failed checks, then 通读 (rules: job.rs).

use super::*;

#[derive(Clone)]
pub struct Models {
    pub worker: Route,
    pub sup: Route,
    pub wl: Level,
    pub sl: Level,
    pub parallel: usize,
    /// For a request a content check turned down (a cloud model; None: 不用, or it can't be reached).
    pub backup: Option<Route>,
    /// What the two models are told: the parts in use (mine or the built-in ones), read when the job starts.
    pub parts: prompts::Parts,
}

impl Models {
    /// The backup for a request `blocked` sent to (not the same model).
    pub(super) fn backup_for(&self, blocked: &Route) -> Option<&Route> {
        self.backup.as_ref().filter(|b| b.model != blocked.model)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Clean,
    CleanReview,
    Translate,
    TranslateReview,
}

impl Stage {
    /// The chunk file it writes.
    fn file(self) -> &'static str {
        match self {
            Stage::Clean | Stage::CleanReview => "out",
            Stage::Translate | Stage::TranslateReview => "tr",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Stage::Clean => "整理",
            Stage::CleanReview => "整理的精修",
            Stage::Translate => "翻译",
            Stage::TranslateReview => "翻译的精修",
        }
    }
}

pub fn needs_terms(job: &Job) -> bool {
    job.steps == Steps::Translate && job.lang == Lang::EnZh
}

/// What a chunk does next (None: nothing now: it's done, or it waits for the term list).
pub(super) fn next_stage(job: &Job, cj: &ChunkJob, terms_ready: bool) -> Option<Stage> {
    if cj.state == State::Pending {
        return Some(Stage::Clean);
    }
    if job.refine && !cj.reviewed {
        return Some(Stage::CleanReview);
    }
    if job.steps == Steps::Translate {
        if cj.tr == State::Pending {
            return terms_ready.then_some(Stage::Translate);
        }
        if job.refine && cj.tr != State::Skipped && !cj.tr_reviewed {
            return Some(Stage::TranslateReview);
        }
    }
    None
}

/// All its steps done.
pub(super) fn finished(job: &Job, cj: &ChunkJob) -> bool {
    next_stage(job, cj, true).is_none()
}

pub(super) fn terms_ready(job: &Job) -> bool {
    job.terms.is_some() || !needs_terms(job)
}

pub(super) struct Ctx {
    models: Models,
    md: bool,
    english: bool,
    lang: Lang,
    wishes: String,
    /// 前置信息 is skipped: only its title is translated.
    title_only: bool,
    blocks: Arc<Vec<Block>>,
    pages_dir: PathBuf,
    rendered: usize,
    fixes: AtomicU32,
    fixes_cap: u32,
    worker_requests: AtomicU32,
    supervisor_requests: AtomicU32,
}

impl Ctx {
    fn count(&self, sup: bool) {
        if sup { &self.supervisor_requests } else { &self.worker_requests }.fetch_add(1, Ordering::SeqCst);
    }
}

pub(super) enum Res {
    Done(String),
    Accepted(String, String),
    Split(usize),
    Stop(String),
}

pub(super) struct Outcome {
    start: usize,
    stage: Stage,
    res: Res,
    requests: u32,
    fixes: u32,
    seconds: u64,
    notes: Vec<String>,
    by_supervisor: bool,
}

impl Outcome {
    fn new(start: usize, stage: Stage, fixes: u32) -> Outcome {
        Outcome { start, stage, res: Res::Stop(String::new()), requests: 0, fixes, seconds: 0, notes: vec![], by_supervisor: false }
    }
}

/// What a task under way ends with.
pub(super) enum Finished {
    Chunk(Outcome),
    /// The list, or why not; and whether the backup model made it.
    Terms(Result<(Vec<Term>, String), String>, bool),
}

pub(super) fn chunk_file(folder: &Path, start: usize, ext: &str) -> PathBuf {
    work_dir(folder).join("chunks").join(format!("{start:06}.{ext}"))
}

pub(super) fn tail(text: &str) -> String {
    let n = text.chars().count();
    text.chars().skip(n.saturating_sub(BEFORE_CHARS)).collect()
}

pub(super) fn wishes(job: &Job) -> String {
    prompts::wishes(&job.style, &job.domains, &job.prompt)
}

/// The text cut to about `room` tokens (and whether it was cut).
pub(super) fn fit(text: &str, room: i64) -> (String, bool) {
    let est = context::estimate(text);
    if est <= room {
        return (text.to_string(), false);
    }
    let keep = (text.chars().count() as f64 * room as f64 / est as f64) as usize;
    (text.chars().take(keep).collect(), true)
}

/// The term list (the Supervisor, with its lookup), as a task beside the rest.
pub(super) fn terms_task(job: &Job, text: &str, m: &Models, lookup: Lookup) -> impl std::future::Future<Output = Finished> + Send + 'static {
    let (from, to) = job.lang.says();
    let room = (m.sup.window / 2 - 6000).max(2000);
    let (body, cut) = fit(text, room);
    let system = prompts::terms_system(&m.parts.terms, from, to, &wishes(job), lookup != Lookup::Off);
    let user = prompts::terms_message(&job.name, &body, cut);
    let m = m.clone();
    async move {
        let level = terms_level(&m.sl);
        let mut asked = search::ask(&m.sup, &level, &system, &user, reply_room(&m.sup, 8000, &level), &lookup).await;
        // blocked by Alibaba's content check: the backup model, without looking up
        let backup = if matches!(&asked, Err(e) if e == provider::failure::INSPECTED) { m.backup_for(&m.sup).cloned() } else { None };
        if let Some(b) = &backup {
            let level = terms_level(&m.wl);
            asked = search::ask(b, &level, &system, &user, reply_room(b, 8000, &level), &Lookup::Off).await.map(|(t, _)| (t, by_backup("定术语表", &m)));
        }
        let r = asked.and_then(|(reply, how)| {
            let (terms, whole) = terms_in(&reply).ok_or("术语表的回答读不懂")?;
            Ok((terms, if whole { how } else { format!("{how}，回答不完整，用了读得出的部分") }))
        });
        Finished::Terms(r, backup.is_some())
    }
}

/// Picking terms and their usual renderings needs knowledge more than long thought: at most 低.
pub(super) fn terms_level(level: &Level) -> Level {
    if level.thinking() { Level::word("low") } else { Level::off() }
}

/// The term list in a reply, and whether the reply was whole (a cut-off one gives its complete entries).
pub(super) fn terms_in(reply: &str) -> Option<(Vec<Term>, bool)> {
    let keep = |terms: Vec<Term>| terms.into_iter().filter(|t| !t.source.trim().is_empty() && !t.target.trim().is_empty()).take(120).collect::<Vec<_>>();
    if let Some(terms) = chunk::json_in(reply).and_then(|v| serde_json::from_value::<Vec<Term>>(v["terms"].clone()).ok()) {
        return Some((keep(terms), true));
    }
    let terms: Vec<Term> = chunk::json_objects(reply).into_iter().filter(|v| v.get("source").is_some() && v.get("target").is_some()).filter_map(|v| serde_json::from_value(v).ok()).collect();
    (!terms.is_empty()).then(|| (keep(terms), false))
}

/// The terms a text has (all of them when `text` is None), as lines.
pub(super) fn terms_lines(terms: &[Term], text: Option<&str>) -> String {
    let lower = text.map(str::to_lowercase);
    terms
        .iter()
        .filter(|t| lower.as_deref().is_none_or(|l| l.contains(&t.source.to_lowercase())))
        .take(80)
        .map(|t| if t.note.trim().is_empty() { format!("- {} → {}", t.source, t.target) } else { format!("- {} → {}（{}）", t.source, t.target, t.note.trim()) })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The chunks' steps, `parallel` at a time, the earliest chunk first; `set` may hold the term list.
/// Stops scheduling at the first step that has to stop (the ones under way finish and are kept).
pub(super) async fn work(report: &Report, folder: &Path, job: &mut Job, blocks: &Arc<Vec<Block>>, models: &Models, mut set: JoinSet<Finished>) -> Result<(), String> {
    std::fs::create_dir_all(work_dir(folder).join("chunks")).map_err(|e| format!("没能写中间结果：{e}"))?;
    let parallel = models.parallel.max(1);
    let ctx = Arc::new(Ctx {
        models: Models { parallel, ..models.clone() },
        md: job.md,
        english: job.english_only,
        lang: job.lang,
        wishes: wishes(job),
        title_only: job.skip.contains(&Part::Front),
        blocks: blocks.clone(),
        pages_dir: work_dir(folder).join("pages"),
        rendered: job.rendered,
        fixes: AtomicU32::new(job.fixes),
        fixes_cap: fixes_cap(job.chunks.len()),
        worker_requests: AtomicU32::new(job.worker_requests),
        supervisor_requests: AtomicU32::new(job.supervisor_requests),
    });
    let mut busy: HashSet<usize> = HashSet::new();
    let mut failure: Option<String> = None;
    let progress = |report: &Report, job: &Job| {
        let n = job.chunks.len();
        let cleaned = job.chunks.iter().filter(|c| c.state != State::Pending).count();
        let translated = job.chunks.iter().filter(|c| c.tr != State::Pending).count();
        report.step(&if job.steps == Steps::Translate { format!("整理 {cleaned}/{n} · 翻译 {translated}/{n}") } else { format!("整理 {cleaned}/{n}") });
        report.counts(job);
    };
    progress(report, job);
    loop {
        if failure.is_none() {
            let ready = terms_ready(job);
            while busy.len() < parallel {
                let pick = job.chunks.iter().enumerate().find_map(|(k, cj)| if busy.contains(&cj.chunk.start) { None } else { next_stage(job, cj, ready).map(|s| (k, s)) });
                let Some((k, stage)) = pick else { break };
                let cj = &job.chunks[k];
                let c = cj.chunk.clone();
                let n = job.chunks.len();
                busy.insert(c.start);
                let read = |ext: &str, start: usize| std::fs::read_to_string(chunk_file(folder, start, ext)).unwrap_or_default();
                let previous = (k > 0).then(|| job.chunks[k - 1].chunk.clone());
                let ctx = ctx.clone();
                match stage {
                    Stage::Clean => {
                        let before = previous.map(|p| tail(&chunk::source_text(blocks, &p, false))).unwrap_or_default();
                        let fixes = cj.fixes;
                        set.spawn(async move { Finished::Chunk(clean_one(ctx, c, k + 1, n, before, fixes).await) });
                    }
                    Stage::CleanReview => {
                        let (source, output, pages) = (chunk::source_text(blocks, &c, false), read("out", c.start), chunk::image_pages(blocks, &c));
                        set.spawn(async move { Finished::Chunk(review_one(ctx, c, Stage::CleanReview, source, output, pages).await) });
                    }
                    Stage::Translate => {
                        let source = read("out", c.start);
                        let before = previous.map(|p| tail(&read("out", p.start))).unwrap_or_default();
                        let terms = terms_lines(job.terms.as_deref().unwrap_or(&[]), Some(&source));
                        let fixes = cj.tr_fixes;
                        set.spawn(async move { Finished::Chunk(translate_one(ctx, c, k + 1, n, source, before, terms, fixes).await) });
                    }
                    Stage::TranslateReview => {
                        let (source, output) = (read("out", c.start), read("tr", c.start));
                        set.spawn(async move { Finished::Chunk(review_one(ctx, c, Stage::TranslateReview, source, output, (0, 0)).await) });
                    }
                }
            }
        }
        let Some(joined) = set.join_next().await else { break };
        match joined {
            Err(e) => {
                failure.get_or_insert(format!("出了意外：{e}"));
            }
            Ok(Finished::Terms(r, backup)) => match r {
                Ok((terms, how)) => {
                    if backup {
                        ctx.count(true);
                    }
                    job.terms_note = format!("{} 条，{how}", terms.len());
                    event(job, format!("术语表定好了：{}", job.terms_note));
                    job.terms = Some(terms);
                }
                Err(e) => {
                    job.terms_note = format!("没定成（{e}），照没有术语表翻");
                    event(job, format!("术语表{}", job.terms_note));
                    job.terms = Some(vec![]);
                }
            },
            Ok(Finished::Chunk(o)) => {
                busy.remove(&o.start);
                handle(folder, job, blocks, o, &mut failure)?;
            }
        }
        job.fixes = ctx.fixes.load(Ordering::SeqCst);
        job.worker_requests = ctx.worker_requests.load(Ordering::SeqCst);
        job.supervisor_requests = ctx.supervisor_requests.load(Ordering::SeqCst);
        save(folder, job)?;
        progress(report, job);
    }
    match failure {
        Some(f) => Err(f),
        None => Ok(()),
    }
}

/// A chunk's step ended: its file, its state, a split, a stop.
pub(super) fn handle(folder: &Path, job: &mut Job, blocks: &[Block], o: Outcome, failure: &mut Option<String>) -> Result<(), String> {
    let Some(k) = job.chunks.iter().position(|c| c.chunk.start == o.start) else { return Ok(()) };
    {
        let cj = &mut job.chunks[k];
        cj.requests += o.requests;
        if o.stage == Stage::Translate { cj.tr_fixes = o.fixes } else if o.stage == Stage::Clean { cj.fixes = o.fixes }
        cj.seconds += o.seconds;
        cj.notes.extend(o.notes);
        cj.by_supervisor |= o.by_supervisor;
    }
    let write = |text: &str| std::fs::write(chunk_file(folder, o.start, o.stage.file()), text).map_err(|e| format!("没能写中间结果：{e}"));
    let done = |cj: &mut ChunkJob, state: State| match o.stage {
        Stage::Clean => cj.state = state,
        Stage::CleanReview => cj.reviewed = true,
        Stage::Translate => cj.tr = state,
        Stage::TranslateReview => cj.tr_reviewed = true,
    };
    match o.res {
        Res::Done(text) => {
            write(&text)?;
            done(&mut job.chunks[k], State::Done);
        }
        Res::Accepted(text, reason) => {
            write(&text)?;
            done(&mut job.chunks[k], State::Accepted);
            job.chunks[k].notes.push(format!("Supervisor 接受了{}：{reason}", o.stage.name()));
        }
        Res::Split(at) => {
            let old = job.chunks.remove(k);
            for (i, c) in [Chunk { end: at, ..old.chunk.clone() }, Chunk { start: at, ..old.chunk.clone() }].into_iter().enumerate() {
                let mut cj = new_chunk(job, blocks, c);
                if i == 0 {
                    (cj.requests, cj.notes) = (old.requests, old.notes.clone());
                }
                job.chunks.insert(k + i, cj);
            }
            event(job, format!("第 {} 块拆成了两块", k + 1));
        }
        Res::Stop(reason) => {
            let (a, b) = job.chunks[k].pages;
            event(job, format!("第 {} 块{}停下：{reason}", k + 1, o.stage.name()));
            failure.get_or_insert(if a > 0 { format!("第 {} 块（原文第 {a}～{b} 页）{}：{reason}", k + 1, o.stage.name()) } else { format!("第 {} 块{}：{reason}", k + 1, o.stage.name()) });
        }
    }
    Ok(())
}

/// The pages' images for a cloud model (the mock doesn't get them).
pub(super) fn page_images(ctx: &Ctx, route: &Route, pages: (usize, usize)) -> Vec<Image> {
    if ctx.rendered == 0 || pages.0 == 0 || !matches!(route.target, Target::Cloud { .. }) {
        return vec![];
    }
    (pages.0..=pages.1).take(IMAGES_A_CHUNK).filter_map(|n| std::fs::read(ctx.pages_dir.join(pdf::page_name(n))).ok()).map(|d| Image { media_type: "image/jpeg".into(), data: office::base64(&d) }).collect()
}

/// What the Supervisor chose for a step that failed its check.
pub(super) enum Decision {
    Retry(Option<String>),
    Split(usize),
    Think,
    Supervisor,
    Accept(String),
    Stop(String),
    /// Why not: the request failed, or no usable answer.
    Unreadable(String),
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn ask_fix(ctx: &Ctx, k: usize, n: usize, part: Part, cuts: Option<&[usize]>, source: &str, output: &str, said: &str, images: Vec<Image>, notes: &mut Vec<String>) -> Decision {
    let m = &ctx.models;
    ctx.count(true);
    let asked = ask_sup(m, &m.sl, prompts::fix_system(&m.parts.fix, cuts.is_none(), ctx.md), prompts::fix_message(k, n, part, cuts, source, output, said), images, 1200).await;
    if let Ok((_, _, true)) = asked {
        ctx.count(true);
        notes.push(by_backup("排查", m));
    }
    let d = match asked {
        Err(e) => return Decision::Unreadable(format!("请求失败：{e}")),
        Ok((t, cut, _)) => match chunk::json_in(&t) {
            Some(d) => d,
            None if cut => return Decision::Unreadable("回答到了长度上限".into()),
            None => return Decision::Unreadable(format!("回答里没有 JSON：{}", t.trim().chars().take(80).collect::<String>())),
        },
    };
    let field = |f: &str| d[f].as_str().unwrap_or("").trim().to_string();
    match d["action"].as_str().unwrap_or("") {
        "retry" => Decision::Retry(Some(field("hint")).filter(|h| !h.is_empty())),
        "split" => field("at").trim_start_matches(['c', 'C']).parse::<usize>().ok().filter(|a| cuts.is_some_and(|c| c.contains(a))).map_or_else(|| Decision::Unreadable(format!("拆分点「{}」不能切", field("at"))), Decision::Split),
        "think" => Decision::Think,
        "supervisor" => Decision::Supervisor,
        "accept" => Decision::Accept(field("reason")),
        "stop" => Decision::Stop(field("reason")),
        a => Decision::Unreadable(format!("没有这种做法：「{a}」")),
    }
}

/// After a failed Worker request: wait and ask again (15 s, then 45 s: the three requests that stopped
/// Pargent broke off within the same three minutes on OpenRouter), then the backup model, then stop.
pub(super) enum Again {
    Wait(Duration),
    Backup(String),
    Stop,
}

pub(super) fn again<'a>(e: &str, tries: &mut usize, route: &Route, backup: &mut Option<&'a Route>, m: &'a Models) -> Again {
    // the key, the credit or the request itself: asking again won't help
    let hopeless = [provider::failure::UNAUTHORIZED, provider::failure::CREDITS].contains(&e) || provider::rejected(e);
    if !hopeless && *tries < 2 {
        let secs = if matches!(route.target, Target::Mock { .. }) { 0 } else { [15, 45][*tries] };
        *tries += 1;
        return Again::Wait(Duration::from_secs(secs));
    }
    match m.backup_for(route).filter(|_| backup.is_none()) {
        Some(b) => {
            *backup = Some(b);
            *tries = 2;
            Again::Backup(b.name.clone())
        }
        None => Again::Stop,
    }
}

/// The source just before a chunk and just after it (8 blocks each): what its page images also show.
pub(super) fn neighbor_text(blocks: &[Block], c: &Chunk) -> (String, String) {
    let around = |start: usize, end: usize| chunk::source_text(blocks, &Chunk { start, end, ..Default::default() }, false);
    (around(c.start.saturating_sub(8), c.start), around(c.end, (c.end + 8).min(blocks.len())))
}

/// 整理 one chunk: the Worker, the checks, the Supervisor when they fail.
pub(super) async fn clean_one(ctx: Arc<Ctx>, c: Chunk, k: usize, n: usize, before: String, prior_fixes: u32) -> Outcome {
    let started = Instant::now();
    let blocks = ctx.blocks.clone();
    let m = &ctx.models;
    let marked = chunk::source_text(&blocks, &c, true);
    let plain = chunk::source_text(&blocks, &c, false);
    let neighbors = neighbor_text(&blocks, &c);
    let pages = chunk::pages(&blocks, &c);
    let mut o = Outcome::new(c.start, Stage::Clean, prior_fixes);
    let (mut hint, mut think, mut tries, mut backup, mut roomier): (Option<String>, bool, usize, Option<&Route>, bool) = (None, false, 0, None, false);
    o.res = loop {
        let strong = Level::word("high");
        let (route, level) = if let Some(b) = backup { (b, &m.wl) } else if o.by_supervisor { (&m.sup, &m.sl) } else if think { (&m.worker, &strong) } else { (&m.worker, &m.wl) };
        let images = page_images(&ctx, route, chunk::image_pages(&blocks, &c));
        let system = prompts::worker_system(&ctx.models.parts.worker, ctx.md, ctx.english, c.part, !images.is_empty());
        let user = prompts::worker_message(&WorkerAsk { note: &c.note, hint: hint.as_deref(), part: c.part, pages, k, n, before: &before, source: &marked });
        let max = reply_room(route, context::estimate(&marked) * 2 + 1024, level) + if roomier { 16_384 } else { 0 };
        o.requests += 1;
        ctx.count(o.by_supervisor);
        let (text, cut) = match ask(route, level, system, user, images, max).await {
            Ok(x) => x,
            // Alibaba's content check: the backup model does this chunk (asking again won't help)
            Err(e) if e == provider::failure::INSPECTED && backup.is_none() && m.backup_for(route).is_some() => {
                backup = m.backup_for(route);
                o.notes.push(format!("整理被阿里云的内容审核拦下，这一块改用备用模型 {}", backup.map_or("", |b| b.name.as_str())));
                continue;
            }
            Err(e) => match again(&e, &mut tries, route, &mut backup, m) {
                Again::Wait(s) => {
                    o.notes.push(format!("整理的请求失败（{e}），{} 秒后再试", s.as_secs()));
                    tokio::time::sleep(s).await;
                    continue;
                }
                Again::Backup(b) => {
                    o.notes.push(format!("整理的请求又失败了（{e}），这一块改用备用模型 {b}"));
                    continue;
                }
                Again::Stop => break Res::Stop(format!("请求失败：{e}")),
            },
        };
        let (output, made_up) = prompts::drop_made_up_images(&plain, prompts::money(&plain, prompts::cleaned(&text)));
        if made_up > 0 {
            o.notes.push(format!("整理结果里有 {made_up} 张原文没有的图（模型编的地址），程序删掉了"));
        }
        let (output, links) = prompts::drop_made_up_links(&plain, output);
        if links > 0 {
            o.notes.push(format!("整理结果里有 {links} 个原文没有的链接，程序只留了文字"));
        }
        // thinking took the whole reply (a model that won't stop thinking): more room, no Supervisor
        if output.trim().is_empty() && cut && !roomier {
            roomier = true;
            o.notes.push("整理的回复长度被思考用完了，没写出结果，多留空间再试一次".into());
            continue;
        }
        // even one block copied off a page image from the chunk just before or after
        let output = match check::trim_neighbors(&plain, &output, &neighbors.0, &neighbors.1) {
            Some((kept, n)) => {
                o.notes.push(format!("结果头尾有照原页图抄来的前后块的内容，程序删掉了 {n} 段"));
                kept
            }
            None => output,
        };
        let mut issues = check::check(&plain, &output, cut);
        if !ctx.md {
            issues.extend(check::heading_style(&plain, &output));
        }
        if issues.is_empty() {
            break Res::Done(output);
        }
        // copied off a page image from the chunk before or after: taken off by the program when the rest passes
        if issues.iter().any(|i| i.code == "added") {
            if let Some((kept, n)) = check::trim_copied(&plain, &output) {
                if check::check(&plain, &kept, cut).is_empty() && (ctx.md || check::heading_style(&plain, &kept).is_none()) {
                    o.notes.push(format!("结果头尾有照原页图抄来的别的块的内容，程序删掉了 {n} 段"));
                    break Res::Done(kept);
                }
            }
        }
        let said = check::said(&issues);
        o.notes.push(format!("整理的检查没过：{said}"));
        if o.fixes >= FIXES_PER_CHUNK || ctx.fixes.load(Ordering::SeqCst) >= ctx.fixes_cap {
            break Res::Stop(format!("整理了几次都没通过检查（{said}）"));
        }
        o.fixes += 1;
        ctx.fixes.fetch_add(1, Ordering::SeqCst);
        o.requests += 1;
        let cuts: Vec<usize> = (c.start + 1..c.end).filter(|i| mmd::cuttable(&blocks, *i)).collect();
        match ask_fix(&ctx, k, n, c.part, Some(&cuts), &plain, &output, &said, page_images(&ctx, &m.sup, chunk::image_pages(&blocks, &c)), &mut o.notes).await {
            Decision::Retry(h) => {
                o.notes.push(format!("Supervisor：带提示重做（{}）", h.as_deref().unwrap_or("没写提示")));
                hint = h;
            }
            Decision::Split(a) => {
                o.notes.push(format!("Supervisor：从 c{a} 拆成两块重做"));
                break Res::Split(a);
            }
            Decision::Think => {
                think = true;
                o.notes.push("Supervisor：打开思考重做".into());
            }
            Decision::Supervisor => {
                (o.by_supervisor, backup) = (true, None);
                o.notes.push("Supervisor：这一块它自己来整理".into());
            }
            Decision::Accept(r) => break Res::Accepted(output, r),
            Decision::Stop(r) => break Res::Stop(format!("Supervisor 让停下：{r}")),
            Decision::Unreadable(why) => o.notes.push(format!("Supervisor 没给出能用的做法（{why}），照原样重做")),
        }
    };
    o.seconds = started.elapsed().as_secs();
    o
}

/// 翻译 one chunk (简繁: OpenCC's draft, looked over by the Worker); the checks, the Supervisor.
#[allow(clippy::too_many_arguments)]
pub(super) async fn translate_one(ctx: Arc<Ctx>, c: Chunk, k: usize, n: usize, source: String, before: String, terms: String, prior_fixes: u32) -> Outcome {
    let started = Instant::now();
    let m = &ctx.models;
    let mut o = Outcome::new(c.start, Stage::Translate, prior_fixes);
    let (from, to) = ctx.lang.says();
    let draft = match ctx.lang.script().map(|t| script::convert(&source, t)) {
        Some(Ok(d)) => Some(d),
        Some(Err(e)) => {
            o.res = Res::Stop(e);
            return o;
        }
        None => None,
    };
    let title_only = c.part == Part::Front && ctx.title_only;
    let (mut hint, mut think, mut tries, mut backup, mut roomier): (Option<String>, bool, usize, Option<&Route>, bool) = (None, false, 0, None, false);
    o.res = loop {
        let strong = Level::word("high");
        let (route, level) = if let Some(b) = backup { (b, &m.wl) } else if o.by_supervisor { (&m.sup, &m.sl) } else if think { (&m.worker, &strong) } else { (&m.worker, &m.wl) };
        let (system, user) = match &draft {
            Some(d) => {
                let mut user = prompts::script_message(&source, d);
                if let Some(h) = &hint {
                    user = format!("【Supervisor 的提示】上一次没通过检查。{h}\n\n{user}");
                }
                (prompts::script_system(&ctx.models.parts.script, ctx.lang.script() == Some(true), &ctx.wishes), user)
            }
            None => (prompts::translate_system(&ctx.models.parts.translate, from, to, ctx.md, &ctx.wishes, title_only), prompts::translate_message(&TranslateAsk { note: &c.note, hint: hint.as_deref(), part: c.part, k, n, terms: &terms, before: &before, source: &source })),
        };
        let max = reply_room(route, context::estimate(&source) * 3 + 1024, level) + if roomier { 16_384 } else { 0 };
        o.requests += 1;
        ctx.count(o.by_supervisor);
        let (text, cut) = match ask(route, level, system, user, vec![], max).await {
            Ok(x) => x,
            // Alibaba's content check: the backup model does this chunk (asking again won't help)
            Err(e) if e == provider::failure::INSPECTED && backup.is_none() && m.backup_for(route).is_some() => {
                backup = m.backup_for(route);
                o.notes.push(format!("翻译被阿里云的内容审核拦下，这一块改用备用模型 {}", backup.map_or("", |b| b.name.as_str())));
                continue;
            }
            Err(e) => match again(&e, &mut tries, route, &mut backup, m) {
                Again::Wait(s) => {
                    o.notes.push(format!("翻译的请求失败（{e}），{} 秒后再试", s.as_secs()));
                    tokio::time::sleep(s).await;
                    continue;
                }
                Again::Backup(b) => {
                    o.notes.push(format!("翻译的请求又失败了（{e}），这一块改用备用模型 {b}"));
                    continue;
                }
                Again::Stop => break Res::Stop(format!("请求失败：{e}")),
            },
        };
        let (output, links) = prompts::drop_made_up_links(&source, prompts::money(&source, prompts::cleaned(&text)));
        if links > 0 {
            o.notes.push(format!("译文里有 {links} 个原文没有的链接，程序只留了文字"));
        }
        let mut output = output;
        if title_only && keep_authors(&source, &mut output) {
            o.notes.push("译文里的作者和单位被译了，程序换回了原文".into());
        }
        // a traditional character now and then in an English → 简体 translation (DeepSeek's 「中東」)
        let output = match script::simplified(&output) {
            Ok(simple) if ctx.lang == Lang::EnZh && draft.is_none() && simple != output => {
                let n = output.chars().zip(simple.chars()).filter(|(a, b)| a != b).count();
                o.notes.push(format!("译文里混进了 {n} 个繁体字，程序换成了简体字"));
                simple
            }
            _ => output,
        };
        // thinking took the whole reply (a model that won't stop thinking): more room, no Supervisor
        if output.trim().is_empty() && cut && !roomier {
            roomier = true;
            o.notes.push("翻译的回复长度被思考用完了，没写出结果，多留空间再试一次".into());
            continue;
        }
        let mut issues = if draft.is_some() { check::check_script(&source, &output, cut) } else { check::check_translation(&source, &output, cut, !title_only) };
        if !ctx.md {
            issues.extend(check::heading_style(&source, &output));
        }
        if issues.is_empty() {
            break Res::Done(output);
        }
        let said = check::said(&issues);
        o.notes.push(format!("翻译的检查没过：{said}"));
        if o.fixes >= FIXES_PER_CHUNK || ctx.fixes.load(Ordering::SeqCst) >= ctx.fixes_cap {
            break Res::Stop(format!("翻译了几次都没通过检查（{said}）"));
        }
        o.fixes += 1;
        ctx.fixes.fetch_add(1, Ordering::SeqCst);
        o.requests += 1;
        match ask_fix(&ctx, k, n, c.part, None, &source, &output, &said, vec![], &mut o.notes).await {
            Decision::Retry(h) => {
                o.notes.push(format!("Supervisor：带提示重译（{}）", h.as_deref().unwrap_or("没写提示")));
                hint = h;
            }
            Decision::Think => {
                think = true;
                o.notes.push("Supervisor：打开思考重译".into());
            }
            Decision::Supervisor => {
                (o.by_supervisor, backup) = (true, None);
                o.notes.push("Supervisor：这一块它自己来翻".into());
            }
            Decision::Accept(r) => break Res::Accepted(output, r),
            Decision::Stop(r) => break Res::Stop(format!("Supervisor 让停下：{r}")),
            Decision::Split(_) => o.notes.push("Supervisor 没给出能用的做法（翻译不能拆块），照原样重译".into()),
            Decision::Unreadable(why) => o.notes.push(format!("Supervisor 没给出能用的做法（{why}），照原样重译")),
        }
    };
    o.seconds = started.elapsed().as_secs();
    o
}

/// 精修: the Supervisor's fixes to a chunk's 整理 or 翻译 (kept as it was when it can't be done).
pub(super) async fn review_one(ctx: Arc<Ctx>, c: Chunk, stage: Stage, source: String, output: String, pages: (usize, usize)) -> Outcome {
    let started = Instant::now();
    let m = &ctx.models;
    let translating = stage == Stage::TranslateReview;
    let mut o = Outcome::new(c.start, stage, 0);
    let images = if translating { vec![] } else { page_images(&ctx, &m.sup, pages) };
    o.requests += 1;
    ctx.count(true);
    let asked = ask_sup(m, &m.sl, prompts::review_system(&m.parts.review, translating, ctx.md), prompts::review_message(&source, &output), images, context::estimate(&output) / 2 + 2000).await;
    if let Ok((_, _, true)) = asked {
        o.requests += 1;
        ctx.count(true);
        o.notes.push(by_backup(stage.name(), m));
    }
    let text = match asked.map(|(reply, cut, _)| (reply, cut)) {
        Ok((reply, cut)) => match prompts::fixes_in(&reply) {
            Some(fixes) => {
                // MMD's \\section*{} turned into a # heading (Sonnet did): the heading style must not change
                let (fixes, restyled): (Vec<_>, Vec<_>) = fixes.into_iter().partition(|f| ctx.md || !prompts::to_markdown_heading(f));
                if !restyled.is_empty() {
                    o.notes.push(format!("{}：{} 处要把 MMD 的标题改成 # 写法，没改", stage.name(), restyled.len()));
                }
                let (mut t, skipped) = prompts::apply(&output, &fixes);
                if translating && c.part == Part::Front && ctx.title_only && keep_authors(&source, &mut t) {
                    o.notes.push(format!("{}改了不翻的作者和单位，程序换回了原文", stage.name()));
                }
                let not = if skipped.is_empty() { String::new() } else { format!("，{} 处没对上原话", skipped.len()) };
                let what: Vec<String> = fixes.iter().filter(|f| !skipped.contains(f)).map(|f| if f.why.trim().is_empty() { format!("「{}」→「{}」", f.find, f.replace) } else { format!("「{}」→「{}」（{}）", f.find, f.replace, f.why.trim()) }).collect();
                let what = if what.is_empty() { String::new() } else { format!("：{}", what.join("；")) };
                o.notes.push(format!("{}：改了 {} 处{not}{what}", stage.name(), fixes.len() - skipped.len()));
                t
            }
            None => {
                o.notes.push(format!("{}的回答读不懂（{}），没改", stage.name(), if cut { "到了长度上限" } else { "没有 JSON" }));
                output
            }
        },
        Err(e) => {
            o.notes.push(format!("{}没成功（{e}），没改", stage.name()));
            output
        }
    };
    o.res = Res::Done(text);
    o.seconds = started.elapsed().as_secs();
    o
}

/// The parts left untranslated, as the page says them.
pub(super) fn kept_parts(job: &Job) -> Vec<&'static str> {
    job.skip.iter().map(|p| if *p == Part::Front { "作者和单位" } else { p.name() }).collect()
}

/// `find` is inside the text's \author{…} (left untranslated with 作者和单位).
pub(super) fn in_author(text: &str, find: &str) -> bool {
    let (Some((start, end)), Some(at)) = (author_span(text), text.find(find)) else { return false };
    at >= start && at < end
}

/// Where the text's \author{…} is (to its closing brace).
pub(super) fn author_span(text: &str) -> Option<(usize, usize)> {
    let start = text.find("\\author{")?;
    let mut depth = 0;
    let end = text[start..].char_indices().find_map(|(i, c)| {
        depth += match c { '{' => 1, '}' => -1, _ => 0 };
        (c == '}' && depth == 0).then_some(start + i + 1)
    });
    Some((start, end.unwrap_or(text.len())))
}

/// 作者和单位 left untranslated: the translation's \author{…} put back as the source has it (DeepSeek
/// translated the affiliations against the request). Whether it changed anything.
pub(super) fn keep_authors(source: &str, output: &mut String) -> bool {
    let (Some((a, b)), Some((c, d))) = (author_span(source), author_span(output)) else { return false };
    if source[a..b] == output[c..d] {
        return false;
    }
    output.replace_range(c..d, &source[a..b]);
    true
}

/// 通读: the Supervisor reads the translation (in windows when it doesn't fit) for what spans chunks;
/// a fix is applied where its words are in exactly one chunk, once.
pub(super) async fn read_through(report: &Report, folder: &Path, job: &mut Job, m: &Models) -> Result<(), String> {
    let sup = &m.sup;
    report.step("通读…");
    let read = |start: usize| std::fs::read_to_string(chunk_file(folder, start, "tr")).unwrap_or_default();
    let ks: Vec<usize> = (0..job.chunks.len()).filter(|k| job.chunks[*k].tr != State::Skipped).collect();
    let room = (sup.window * 4 / 10 - 6000).max(3000);
    let mut windows: Vec<Vec<usize>> = vec![];
    let mut size = 0;
    for k in ks {
        let t = context::estimate(&read(job.chunks[k].chunk.start));
        if windows.is_empty() || size + t > room {
            windows.push(vec![]);
            size = 0;
        }
        size += t;
        windows.last_mut().unwrap().push(k);
    }
    let terms = terms_lines(job.terms.as_deref().unwrap_or(&[]), None);
    let kept = kept_parts(job);
    let (mut applied, mut skipped, mut read_n, mut failed_n) = (vec![], vec![], 0, 0);
    for w in &windows {
        let text: String = w.iter().map(|k| format!("⟦第 {} 块⟧\n{}\n\n", k + 1, read(job.chunks[*k].chunk.start))).collect();
        let left = check::leftovers(&text);
        // nothing across chunks to check when no article goes on into the next chunk (one chunk, or an article each)
        if !w.windows(2).any(|p| job.chunks[p[0]].chunk.article == job.chunks[p[1]].chunk.article) && left.is_empty() {
            continue;
        }
        let blocks = w.iter().map(|k| (k + 1).to_string()).collect::<Vec<_>>().join("、");
        job.supervisor_requests += 1;
        report.counts(job);
        let asked = ask_sup(m, &m.sl, prompts::read_system(&m.parts.read), prompts::read_message(&terms, &text, &left, &kept), vec![], 4000).await;
        if let Ok((_, _, true)) = asked {
            job.supervisor_requests += 1;
            job.read_notes.push(by_backup("通读", m));
        }
        let fixes = match asked.map(|(reply, cut, _)| (reply, cut)) {
            Ok((reply, cut)) => match prompts::fixes_in(&reply).filter(|_| !cut) {
                Some(f) => f,
                None => {
                    failed_n += 1;
                    job.read_notes.push(format!("第 {blocks} 块通读失败（{}）", if cut { "回复被截断" } else { "没有有效 JSON" }));
                    continue;
                }
            },
            Err(e) => {
                failed_n += 1;
                job.read_notes.push(format!("第 {blocks} 块通读失败（{e}）"));
                continue;
            }
        };
        read_n += 1;
        for f in fixes {
            let hits: Vec<usize> = w.iter().copied().filter(|k| !f.find.is_empty() && read(job.chunks[*k].chunk.start).contains(&f.find)).collect();
            let why_not = match hits.as_slice() {
                _ if f.find == f.replace => Some("没有改动"),
                [] => Some("哪块都没有这句原话"),
                [k] if read(job.chunks[*k].chunk.start).matches(&f.find).count() > 1 => Some("这句原话出现了好几次"),
                [k] if job.skip.contains(&Part::Front) && job.chunks[*k].chunk.part == Part::Front && in_author(&read(job.chunks[*k].chunk.start), &f.find) => Some("是不翻的作者和单位"),
                [_] => None,
                _ => Some("这句原话出现了好几次"),
            };
            if let Some(why) = why_not {
                skipped.push(format!("没改：「{}」（{why}）", f.find.chars().take(40).collect::<String>().replace('\n', " ")));
                continue;
            }
            let start = job.chunks[hits[0]].chunk.start;
            let text = read(start).replacen(&f.find, &f.replace, 1);
            std::fs::write(chunk_file(folder, start, "tr"), text).map_err(|e| format!("没能写中间结果：{e}"))?;
            applied.push(if f.why.trim().is_empty() { format!("「{}」→「{}」", f.find, f.replace) } else { format!("「{}」→「{}」（{}）", f.find, f.replace, f.why.trim()) });
        }
    }
    let not = if skipped.is_empty() { String::new() } else { format!("，{} 处没改", skipped.len()) };
    job.read_notes.insert(0, if failed_n > 0 { format!("读了 {read_n} 段，失败 {failed_n} 段，改了 {} 处{not}", applied.len()) } else if read_n > 0 { format!("读了 {read_n} 段，改了 {} 处{not}", applied.len()) } else if job.chunks.len() > 1 { "每篇文章只有一块，也没有漏译的英文词，不用通读".into() } else { "只有一块，也没有漏译的英文词，不用通读".into() });
    job.read_notes.extend(applied);
    job.read_notes.extend(skipped);
    // the translation is whole without it: a part that couldn't be read is said, and the files still come out
    job.read_through = true;
    event(job, &if failed_n > 0 { format!("通读完了，失败 {failed_n} 段") } else { "通读完了".to_string() });
    save(folder, job)
}
