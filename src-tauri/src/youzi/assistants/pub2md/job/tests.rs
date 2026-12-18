use super::super::mmd::tests::PAPER;
use super::*;
use std::io::Write;
use crate::youzi::cloud::Think;

fn mock(window: i64) -> Route {
    Route { target: Target::Mock { thinking: false, bill: None }, model: "local:mock".into(), name: "Mock".into(), window, think: Think::Switch, level: crate::youzi::cloud::Level::on() }
}

fn models(parallel: usize) -> Models {
    Models { worker: mock(32_768), sup: mock(32_768), wl: Level::off(), sl: Level::word("high"), parallel, backup: None, parts: Default::default() }
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn unpack_points_images_at_assets() {
    let crop = "https://cdn.mathpix.com/cropped/xyz-1.jpg?height=396&width=423&top_left_y=172&top_left_x=56";
    let text = format!("\\includegraphics[max width=\\textwidth]{{https://cdn.mathpix.com/cropped/abc-03.jpg?height=1127&width=775}}\n\n![](https://cdn.mathpix.com/cropped/missing.jpg?x=1)\n\n![](images/def.png)\n\n![]({crop})");
    // Mathpix's zip names a cropped image by its link's numbers
    let zip = zip_of(&[("doc/doc.mmd", b"zip text"), ("doc/images/abc-03.jpg", b"jpg"), ("doc/images/def.png", b"png"), ("doc/images/xyz-1_396_423_172_56.jpg", b"jpg")]);
    let (t, images, links) = unpack(&zip, Some(text)).unwrap();
    assert!(unpack(&zip_of(&[("doc/doc.mmd", b"![](./images/def.png)"), ("doc/images/def.png", b"png")]), None).unwrap().0 == "![](assets/def.png)");
    assert_eq!(links, [("abc-03.jpg".to_string(), "https://cdn.mathpix.com/cropped/abc-03.jpg?height=1127&width=775".to_string()), ("xyz-1_396_423_172_56.jpg".to_string(), crop.to_string())]);
    assert!(t.contains("{assets/abc-03.jpg}") && t.contains("(https://cdn.mathpix.com/cropped/missing.jpg?x=1)") && t.contains("(assets/def.png)") && t.contains("(assets/xyz-1_396_423_172_56.jpg)"), "{t}");
    assert_eq!(images.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["abc-03.jpg", "def.png", "xyz-1_396_423_172_56.jpg"]);
    // no downloaded text: the zip's
    assert_eq!(unpack(&zip, None).unwrap().0, "zip text");
    assert!(unpack(b"not a zip", None).is_err());
    assert!(unpack(&zip_of(&[("a.jpg", b"x")]), None).unwrap_err().contains("没有文字"));
}

#[test]
fn a_step_blocked_by_the_content_check_goes_to_the_backup() {
    // the mock turns 审核测试 down for a model that thinks
    let thinker = |model: &str| Route { target: Target::Mock { thinking: true, bill: None }, model: model.into(), ..mock(32_768) };
    let backup = Route { model: "cloud:deepseek-flash".into(), name: "DeepSeek Flash".into(), ..mock(32_768) };
    let dir = crate::db::tests::temp_dir("pub2md-inspected");
    let text = PAPER.replacen("Attention Is All You Need", "Attention Is All You Need 审核测试", 1);
    let (mut job, blocks) = job_for(&dir, &text, Steps::Translate);
    let mut m = Models { worker: mock(32_768), sup: thinker("cloud:qwen"), wl: Level::off(), sl: Level::word("high"), parallel: 4, backup: Some(backup.clone()), parts: Default::default() };
    tauri::async_runtime::block_on(plan(&Report::none(), &dir, &mut job, &blocks, &m)).unwrap();
    assert!(job.planned && job.events.iter().any(|e| e.ends_with("审定切块被阿里云的内容审核拦下，改用备用模型 DeepSeek Flash")) && (job.worker_requests, job.supervisor_requests) == (0, 2), "{:?}", job.events);
    assert!(matches!(tauri::async_runtime::block_on(terms_task(&job, &text, &m, Lookup::Off)), Finished::Terms(Ok((t, how)), true) if !t.is_empty() && how.starts_with("定术语表被阿里云")));
    // 不用 (or the backup is the model turned down): nothing else to ask
    m.backup = None;
    assert!(matches!(tauri::async_runtime::block_on(terms_task(&job, &text, &m, Lookup::Off)), Finished::Terms(Err(e), false) if e == crate::youzi::provider::failure::INSPECTED));
    m.backup = Some(m.sup.clone());
    assert!(m.backup_for(&m.sup).is_none());
    // the Worker turned down: the backup does the chunk
    let dir = crate::db::tests::temp_dir("pub2md-inspected-worker");
    let (mut job, blocks) = job_for(&dir, &text, Steps::Clean);
    let m = Models { worker: thinker("cloud:qwen-flash"), sup: mock(32_768), wl: Level::word("high"), sl: Level::off(), parallel: 4, backup: Some(backup), parts: Default::default() };
    run_mock(&dir, &mut job, &blocks, m).unwrap();
    let first = &job.chunks[0];
    assert!(job.chunks.iter().all(|c| c.state == State::Done) && !first.by_supervisor && first.notes == ["整理被阿里云的内容审核拦下，这一块改用备用模型 DeepSeek Flash"], "{:?}", first.notes);
}

/// Tokens each route used (by its name) in a real run: (requests, prompt, completion).
static USED: std::sync::Mutex<Vec<(String, i64, i64, i64)>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn used(route: &str, prompt: i64, completion: i64) {
    // each request as it comes (a watcher can add up the cost while it runs)
    eprintln!("[用量] {route} 输入 {prompt} 输出 {completion}");
    let mut u = USED.lock().unwrap_or_else(|e| e.into_inner());
    match u.iter_mut().find(|x| x.0 == route) {
        Some(x) => (x.1, x.2, x.3) = (x.1 + 1, x.2 + prompt, x.3 + completion),
        None => u.push((route.to_string(), 1, prompt, completion)),
    }
}

/// The engine's simulated Mathpix with a ledger of the test's own.
fn simulated(dir: &Path) -> Mathpix {
    Mathpix::with(mathpix::Keys::new("mock-id", "mock-key"), mathpix::Options { transport: Arc::new(mathpix::FakeTransport::echo()), ledger: mathpix::spend::Ledger::At(dir.join("ledgers")), ..mathpix::Options::default() })
}

fn posts(fake: &mathpix::FakeTransport) -> usize {
    fake.requests().iter().filter(|r| r.method == mathpix::Method::Post).count()
}

#[test]
fn past_the_spend_rule_it_waits_for_upload_and_a_quit_never_uploads_twice() {
    let dir = crate::db::tests::temp_dir("pub2md-spend");
    let paper = dir.join("paper.pdf");
    std::fs::write(&paper, pdf::tests::sample_pdf(&["Introduction to the topic.", "Results are good.", "We conclude here."])).unwrap();
    let fake = Arc::new(mathpix::FakeTransport::echo());
    let m = Mathpix::with(mathpix::Keys::new("mock-id", "mock-key"), mathpix::Options { transport: fake.clone(), ledger: mathpix::spend::Ledger::At(dir.join("ledgers")), app: "Pomelo（测试）".into(), ..mathpix::Options::default() });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    m.options.book().record(&mathpix::spend::Entry { at: now, app: "Peck".into(), service: "Mathpix".into(), unit: "page".into(), units: 3999.0, usd: 19.995, estimated: false }).unwrap();
    let folder = dir.join("out");
    std::fs::create_dir_all(work_dir(&folder)).unwrap();
    let mut job = Job { name: "paper".into(), sources: vec![paper.display().to_string()], kind: Some(Kind::Pdf), steps: Steps::Extract, ..Default::default() };
    save(&folder, &job).unwrap();
    let go = |job: &mut Job, report: &Report, cancel: Cancel| tauri::async_runtime::block_on(extract(report, &folder, job, Extraction { mathpix: m.clone(), earlier: None, cancel }));
    // the last day's $19.995 + 3 pages ($0.015) is past the engine's $20 a day: it stops before the upload, nothing sent
    let e = go(&mut job, &Report::none(), Cancel::new()).unwrap_err();
    assert!(e.contains("3 页") && e.contains("$0.015") && e.contains("最近 24 小时已花"), "{e}");
    assert!(load_job(&folder).unwrap().confirm.is_some() && fake.requests().is_empty());
    // 「上传」, then the app quits while Mathpix works (停止 cancels): the upload was saved at once
    approve(&folder).unwrap();
    let mut job = load_job(&folder).unwrap();
    let cancel = Cancel::new();
    let c = cancel.clone();
    let quit = Report(Arc::new(move |ch| {
        if matches!(ch, Change::Step(s) if s.starts_with("Mathpix 识别中")) {
            c.cancel();
        }
    }));
    assert_eq!(go(&mut job, &quit, cancel).unwrap_err(), "已停止");
    let mut job = load_job(&folder).unwrap();
    assert!(job.submitted.is_some() && job.confirm.is_none() && posts(&fake) == 1);
    // 继续: waits and downloads, no second upload; the simulated one isn't in the ledger
    go(&mut job, &Report::none(), Cancel::new()).unwrap();
    assert!(job.extracted && std::fs::read_to_string(folder.join(ORIGINAL)).unwrap().contains("We conclude here."));
    assert_eq!(posts(&fake), 1);
    assert_eq!(m.options.book().entries(std::time::UNIX_EPOCH).len(), 1);
    assert!(log(&job, "完成").contains("- Mathpix：上传了一次（3 页）"), "{}", log(&job, "完成"));
}

#[test]
fn a_word_file_is_quoted_by_its_saved_pages_and_asked_about_without_them() {
    use std::io::Write;
    let dir = crate::db::tests::temp_dir("pub2md-word");
    let docx = |pages: Option<u32>| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"<w:document/>").unwrap();
        if let Some(n) = pages {
            w.start_file("docProps/app.xml", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(format!("<Properties><Pages>{n}</Pages></Properties>").as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    for (pages, asked) in [(Some(3), false), (None, true)] {
        let file = dir.join(format!("notes-{pages:?}.docx"));
        std::fs::write(&file, docx(pages)).unwrap();
        let folder = dir.join(format!("out-{pages:?}"));
        std::fs::create_dir_all(work_dir(&folder)).unwrap();
        let mut job = Job { name: "notes".into(), sources: vec![file.display().to_string()], kind: Some(Kind::Word), steps: Steps::Extract, ..Default::default() };
        let r = tauri::async_runtime::block_on(extract(&Report::none(), &folder, &mut job, Extraction { mathpix: simulated(&dir), earlier: None, cancel: Cancel::new() }));
        match asked {
            false => assert!(r.is_ok() && job.extracted, "{r:?}"),
            true => assert!(r.unwrap_err().contains("页数传上去才知道") && job.confirm.is_some()),
        }
    }
}

#[test]
fn a_job_of_before_1_2_goes_on_from_its_own_upload() {
    let dir = crate::db::tests::temp_dir("pub2md-old");
    let paper = dir.join("paper.pdf");
    std::fs::write(&paper, pdf::tests::sample_pdf(&["One.", "Two."])).unwrap();
    let folder = dir.join("out");
    std::fs::create_dir_all(work_dir(&folder)).unwrap();
    // job.json as 1.1 wrote it: its own pdf_id, the whole file uploaded
    std::fs::write(work_dir(&folder).join(JOB_FILE), serde_json::json!({ "name": "paper", "sources": [paper.display().to_string()], "kind": "pdf", "steps": "extract", "started": "2026-11-20 10:00", "pdfId": "2026_11_20-oldjob", "events": ["10:00:00 上传到了 Mathpix"] }).to_string()).unwrap();
    let mut job = load_job(&folder).unwrap();
    let zip = {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("2026_11_20-oldjob/2026_11_20-oldjob.mmd", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"One.\n\n\\pagebreak\n\nTwo.").unwrap();
        w.finish().unwrap().into_inner()
    };
    let ok = |body: &[u8]| Ok(mathpix::Response { status: 200, body: body.to_vec(), retry_after: None });
    let fake = Arc::new(mathpix::FakeTransport::scripted([ok(br#"{"status":"completed","num_pages":2}"#), ok(b"One.\n\n\\pagebreak\n\nTwo."), ok(&zip)]));
    let m = Mathpix::with(mathpix::Keys::new("id", "key"), mathpix::Options { transport: fake.clone(), ledger: mathpix::spend::Ledger::At(dir.join("ledgers")), ..mathpix::Options::default() });
    tauri::async_runtime::block_on(extract(&Report::none(), &folder, &mut job, Extraction { mathpix: m.clone(), earlier: None, cancel: Cancel::new() })).unwrap();
    assert!(job.extracted && std::fs::read_to_string(folder.join(ORIGINAL)).unwrap().contains("Two."));
    let paths: Vec<String> = fake.requests().iter().map(|r| format!("{:?} {}", r.method, r.path)).collect();
    assert_eq!(paths, ["Get /v3/pdf/2026_11_20-oldjob", "Get /v3/pdf/2026_11_20-oldjob.mmd", "Get /v3/pdf/2026_11_20-oldjob.mmd.zip"]);
    assert!(m.options.book().entries(std::time::UNIX_EPOCH).is_empty());
    assert_eq!(job.submitted.as_ref().map(|s| s.pdf_id()), Some("2026_11_20-oldjob"));
}

fn job_for(dir: &Path, text: &str, steps: Steps) -> (Job, Arc<Vec<Block>>) {
    std::fs::write(dir.join(ORIGINAL), text).unwrap();
    std::fs::create_dir_all(work_dir(dir)).unwrap();
    let (blocks, pages) = mmd::blocks(text);
    let s = Settings::default();
    let job = Job { name: "测试".into(), kind: Some(Kind::Pdf), steps, extracted: true, pages, started: "2026-10-21 10:00".into(), style: s.style, domains: s.domains, skip: s.skip, ..Default::default() };
    (job, Arc::new(blocks))
}

fn one_chunk(job: &mut Job, blocks: &[Block]) {
    job.chunks = vec![new_chunk(job, blocks, Chunk { start: 0, end: blocks.len(), part: Part::Body, article: 1, note: String::new() })];
    job.planned = true;
}

/// The steps after extraction, as steps() runs them, with the mock models.
fn run_mock(dir: &Path, job: &mut Job, blocks: &Arc<Vec<Block>>, m: Models) -> Result<Vec<String>, String> {
    tauri::async_runtime::block_on(async {
        let text = std::fs::read_to_string(original(dir, job)).unwrap();
        let mut set = JoinSet::new();
        if needs_terms(job) && job.terms.is_none() {
            set.spawn(terms_task(job, &text, &m, Lookup::Off));
            job.supervisor_requests += 1;
        }
        if !job.planned {
            plan(&Report::none(), dir, job, blocks, &m).await?;
        }
        work(&Report::none(), dir, job, blocks, &m, set).await?;
        if job.steps == Steps::Translate && !job.read_through {
            read_through(&Report::none(), dir, job, &m).await?;
        }
        assemble(dir, job)
    })
}

#[test]
fn clean_with_the_mock_models() {
    let dir = crate::db::tests::temp_dir("pub2md-flow");
    let (mut job, blocks) = job_for(&dir, PAPER, Steps::Clean);
    tauri::async_runtime::block_on(plan(&Report::none(), &dir, &mut job, &blocks, &Models { worker: mock(4_000), sup: mock(32_768), wl: Level::off(), sl: Level::word("high"), parallel: 4, backup: None, parts: Default::default() })).unwrap();
    assert!(job.planned && job.chunks.len() >= 2 && job.supervisor_requests == 1, "{:?}", job.chunks.len());
    assert!(job.chunks.iter().all(|c| c.chunk.note.starts_with("模拟交代")));
    let names = run_mock(&dir, &mut job, &blocks, models(4)).unwrap();
    assert!(job.chunks.iter().all(|c| c.state == State::Done && c.tr == State::Pending));
    assert_eq!(job.worker_requests as usize, job.chunks.len());
    assert_eq!(names, ["整理稿.mmd"]);
    let out = std::fs::read_to_string(dir.join("整理稿.mmd")).unwrap();
    // the mock Worker gives each chunk back: everything is there, in order, without position lines
    assert!(out.starts_with("\\title{") && out.contains("[2] Dzmitry Bahdanau") && !out.contains("【原文第"));
    assert!(out.find("1 Introduction").unwrap() < out.find("7 Conclusion").unwrap());
    let l = log(&job, "完成");
    assert!(l.contains("| 1 | 1 |") && l.contains("Worker") && l.contains("切成") && !l.contains("| 翻译 |"), "{l}");
    // saved as it went: a reload has the same chunks
    assert_eq!(load_job(&dir).unwrap().chunks, job.chunks);
}

#[test]
fn replies_cut_off_and_room_for_thinking() {
    assert_eq!((fixes_cap(10), fixes_cap(26), fixes_cap(40)), (6, 8, 13));
    let whole = "好的\n{\"terms\":[\n{\"source\":\"Smithsonian\",\"target\":\"史密森学会\",\"note\":\"\"}\n]}";
    assert_eq!(terms_in(whole), Some((vec![Term { source: "Smithsonian".into(), target: "史密森学会".into(), note: String::new() }], true)));
    // cut off inside the third entry; a brace and a quote inside strings don't confuse it
    let cut = "{\"terms\":[\n{\"source\":\"DJT\",\"target\":\"DJT\",\"note\":\"车牌 {\\\"DJT\\\"}\"},\n{\"source\":\"Times\",\"target\":\"《纽约时报》\"},\n{\"source\":\"divisive\",\"target\":\"分裂";
    let (terms, whole) = terms_in(cut).unwrap();
    assert_eq!((terms.iter().map(|t| t.target.as_str()).collect::<Vec<_>>(), whole), (vec!["DJT", "《纽约时报》"], false));
    assert_eq!((terms[0].note.as_str(), terms_in("读不懂"), terms_level(&Level::word("high")), terms_level(&Level::off())), ("车牌 {\"DJT\"}", None, Level::word("low"), Level::off()));
    // reply room: thinking gets its share
    use crate::youzi::cloud::Think;
    let r = |think: Think| Route { think, ..mock(32_768) };
    assert_eq!([reply_room(&r(Think::Switch), 1000, &Level::off()), reply_room(&r(Think::Switch), 1000, &Level::word("medium")), reply_room(&r(Think::Never), 1000, &Level::word("high")), reply_room(&r(Think::Switch), 1000, &Level::word("max"))], [1000, 17_384, 1000, 66_536]);
    // GLM-5.3 thinks at 关 too
    assert_eq!(reply_room(&r(Think::Always), 1000, &Level::off()), 9_192);
}

#[test]
fn translate_with_terms_and_read_through() {
    let dir = crate::db::tests::temp_dir("pub2md-translate");
    let (mut job, blocks) = job_for(&dir, PAPER, Steps::Translate);
    let names = run_mock(&dir, &mut job, &blocks, models(3)).unwrap();
    assert_eq!(names, ["译文.mmd", "整理稿.mmd", TERMS_FILE]);
    let tr = std::fs::read_to_string(dir.join("译文.mmd")).unwrap();
    // the body translated (the mock turns words into 「译」), the references kept as they are
    assert!(tr.contains("译") && tr.contains("[2] Dzmitry Bahdanau. Neural machine translation."), "{tr}");
    assert!(job.chunks.iter().any(|c| c.chunk.part == Part::References && c.tr == State::Skipped));
    assert!(job.chunks.iter().filter(|c| c.chunk.part != Part::References).all(|c| c.tr == State::Done), "{:?}", job.chunks.iter().map(|c| (c.chunk.part, c.tr, c.notes.clone())).collect::<Vec<_>>());
    assert_eq!(job.terms.as_ref().map(|t| t.len()), Some(1));
    assert!(std::fs::read_to_string(dir.join(TERMS_FILE)).unwrap().contains("| Transformer | Transformer |"));
    // plan, term list, read-through: Supervisor; 整理 and 翻译 (not the references): Worker
    let translated = job.chunks.iter().filter(|c| c.tr == State::Done).count();
    assert_eq!((job.supervisor_requests, job.worker_requests as usize), (3, job.chunks.len() + translated));
    assert!(job.read_through && job.read_notes[0].starts_with("读了 1 段，改了 0 处"));
    // the authors and affiliations kept as they are: no fix there (Sol translated one)
    let front = "\\title{\n机器学习教程\n}\n\n\\author{\nF. Pargent \\({ }^{1}\\) \\\\\n\\({ }^{1}\\) Department Psychology, LMU Munich\n}\n\n摘要。";
    assert!(in_author(front, "Department Psychology, LMU Munich") && !in_author(front, "摘要") && !in_author(front, "机器学习教程"));
    let mut tr = front.replace("Department Psychology, LMU Munich", "慕尼黑大学心理学系");
    assert!(keep_authors(front, &mut tr) && tr == front && !keep_authors(front, &mut tr));
    assert!(prompts::read_message("", "译文", &[], &kept_parts(&job)).contains("【照原文不翻的部分】作者和单位、致谢、参考文献、附录"));
    // an article a chunk: nothing across chunks to read
    let asked = job.supervisor_requests;
    let mut each = Job { read_through: false, read_notes: vec![], ..job.clone() };
    for (i, c) in each.chunks.iter_mut().enumerate() {
        c.chunk.article = i + 1;
    }
    tauri::async_runtime::block_on(read_through(&Report::none(), &dir, &mut each, &models(3))).unwrap();
    assert_eq!((each.supervisor_requests, each.read_notes[0].as_str()), (asked, "每篇文章只有一块，也没有漏译的英文词，不用通读"));
    for marker in ["失败测试", "T3空回复测试", "T3截断测试"] {
        let mut broken = Job { read_through: false, read_notes: vec![], ..job.clone() };
        let first = broken.chunks.iter().find(|c| c.tr != State::Skipped).unwrap().chunk.start;
        let path = chunk_file(&dir, first, "tr");
        let original = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{original}\n{marker}")).unwrap();
        tauri::async_runtime::block_on(read_through(&Report::none(), &dir, &mut broken, &models(3))).unwrap();
        assert!(broken.read_notes[0].contains("读了 0 段，失败 1 段"), "{:?}", broken.read_notes);
        assert!(broken.read_notes.iter().any(|n| n.contains("第 1") && n.contains("块通读失败")), "{:?}", broken.read_notes);
        std::fs::write(path, original).unwrap();
    }
    let l = log(&job, "完成");
    assert!(l.contains("| 翻译 |") && l.contains("不翻") && l.contains("## 通读") && l.contains("术语表：1 条"), "{l}");
}

#[test]
fn t3_read_through_counts_the_successes_and_names_the_failed_blocks() {
    let dir = crate::db::tests::temp_dir("pub2md-read-failure");
    let (mut job, _) = job_for(&dir, "One paragraph.\n\nAnother paragraph.", Steps::Translate);
    job.chunks = (0..2).map(|i| ChunkJob { chunk: Chunk { start: i, end: i + 1, part: Part::Body, article: 1, note: String::new() }, tr: State::Done, state: State::Done, ..Default::default() }).collect();
    let text = format!("{} 还有 untranslated 词。", "已经译好。".repeat(700));
    std::fs::create_dir_all(chunk_file(&dir, 0, "tr").parent().unwrap()).unwrap();
    std::fs::write(chunk_file(&dir, 0, "tr"), &text).unwrap();
    std::fs::write(chunk_file(&dir, 1, "tr"), format!("{text} T3截断测试")).unwrap();
    let mut m = models(2);
    m.sup.window = 8192;
    tauri::async_runtime::block_on(read_through(&Report::none(), &dir, &mut job, &m)).unwrap();
    assert!(job.read_notes[0].contains("读了 1 段，失败 1 段"), "{:?}", job.read_notes);
    assert!(job.read_notes.iter().any(|n| n.contains("第 2 块通读失败")), "{:?}", job.read_notes);
}

#[test]
fn refine_reviews_every_chunk() {
    let dir = crate::db::tests::temp_dir("pub2md-refine");
    let (mut job, blocks) = job_for(&dir, "First paragraph of the text, long enough to be a chunk.\n\nSecond paragraph.", Steps::Translate);
    job.refine = true;
    one_chunk(&mut job, &blocks);
    run_mock(&dir, &mut job, &blocks, models(2)).unwrap();
    let c = &job.chunks[0];
    assert!(c.reviewed && c.tr_reviewed && c.notes.iter().any(|n| n.starts_with("整理的精修：改了 0 处")) && c.notes.iter().any(|n| n.starts_with("翻译的精修")));
    // term list, two reviews; one chunk with nothing left in English: no read-through
    assert_eq!((job.supervisor_requests, job.worker_requests), (3, 2));
    assert!(job.read_through && job.read_notes[0].starts_with("只有一块"));
}

#[test]
fn only_translated_text_and_script() {
    let dir = crate::db::tests::temp_dir("pub2md-text");
    let md = dir.join("note.md");
    std::fs::write(&md, "# A Note\n\nThis is a short English note about the model.").unwrap();
    let mut job = Job { name: "note".into(), sources: vec![md.display().to_string()], kind: Some(Kind::Text), steps: Steps::Translate, md: true, ..Default::default() };
    std::fs::create_dir_all(work_dir(&dir)).unwrap();
    take_text(&dir, &mut job).unwrap();
    let blocks = Arc::new(mmd::blocks(&std::fs::read_to_string(original(&dir, &job)).unwrap()).0);
    let names = run_mock(&dir, &mut job, &blocks, models(2)).unwrap();
    assert_eq!(names, ["译文.md", TERMS_FILE]);
    assert!(std::fs::read_to_string(dir.join("译文.md")).unwrap().starts_with("# 译 译"));
    // no 整理: only the translations (and the term list, the cut, the read-through)
    assert_eq!(job.worker_requests as usize, job.chunks.len());
    assert!(log(&job, "完成").contains("做了：翻译"));
    // 简繁: OpenCC, then the model; no term list
    let dir = crate::db::tests::temp_dir("pub2md-script");
    let (mut job, blocks) = job_for(&dir, "开放中文转换是完全由 Rust 实现的。这一段写得长一点，好让检查有足够的字数可以比较长短。", Steps::Translate);
    job.lang = Lang::ZhHant;
    one_chunk(&mut job, &blocks);
    run_mock(&dir, &mut job, &blocks, models(1)).unwrap();
    let tr = std::fs::read_to_string(dir.join("译文.mmd")).unwrap();
    assert!(tr.starts_with("開放中文轉換是完全由 Rust 實現的。"), "{tr}");
    // no term list for 简繁
    assert!(job.terms.is_none() && !dir.join(TERMS_FILE).exists());
}

#[test]
fn a_failing_check_goes_to_the_supervisor() {
    let dir = crate::db::tests::temp_dir("pub2md-fix");
    let text = format!("{}\n\n{}", "检查测试：这是一段比较长的文字，用来让模拟的整理结果第一次少掉一大截。".repeat(12), "第二段，也写得长一点，保证有足够的字数。".repeat(10));
    let (mut job, blocks) = job_for(&dir, &text, Steps::Clean);
    one_chunk(&mut job, &blocks);
    run_mock(&dir, &mut job, &blocks, models(2)).unwrap();
    let c = &job.chunks[0];
    assert_eq!((c.state, c.requests, c.fixes, job.supervisor_requests, job.worker_requests), (State::Done, 3, 1, 1, 2));
    assert!(c.notes[0].starts_with("整理的检查没过：比原文短很多") && c.notes[1].contains("带提示重做"), "{:?}", c.notes);
    // the same in 翻译
    let dir = crate::db::tests::temp_dir("pub2md-trfix");
    let text = format!("检查测试 {}", "The model works well on long inputs and short ones. ".repeat(12));
    let (mut job, blocks) = job_for(&dir, &text, Steps::Translate);
    job.terms = Some(vec![]);
    one_chunk(&mut job, &blocks);
    run_mock(&dir, &mut job, &blocks, models(1)).unwrap();
    let c = &job.chunks[0];
    assert_eq!((c.tr, c.tr_fixes), (State::Done, 1));
    assert!(c.notes.iter().any(|n| n.starts_with("翻译的检查没过：译文比原文短很多")) && c.notes.iter().any(|n| n.contains("带提示重译")), "{:?}", c.notes);
}

#[test]
fn a_failing_request_stops_and_keeps_the_rest() {
    let dir = crate::db::tests::temp_dir("pub2md-stop");
    let text = "First paragraph that is fine.\n\n\\section*{2 Next}\n\n失败测试 in this one.";
    let (mut job, blocks) = job_for(&dir, text, Steps::Clean);
    job.chunks = vec![
        new_chunk(&job, &blocks, Chunk { start: 0, end: 1, part: Part::Body, article: 1, note: String::new() }),
        new_chunk(&job, &blocks, Chunk { start: 1, end: 3, part: Part::Body, article: 1, note: String::new() }),
    ];
    job.chunks[1].pages = (1, 1);
    job.planned = true;
    let e = run_mock(&dir, &mut job, &blocks, models(1)).unwrap_err();
    assert!(e.starts_with("第 2 块") && e.contains("请求失败"), "{e}");
    assert_eq!((job.chunks[0].state, job.chunks[1].state, job.chunks[1].requests), (State::Done, State::Pending, 3));
    assert!(job.chunks[1].notes[0].contains("秒后再试") && job.chunks[1].notes[1].contains("秒后再试"));
    // 继续 picks up the saved job: only the second chunk is left
    assert_eq!(load_job(&dir).unwrap().chunks.iter().filter(|c| c.state == State::Pending).count(), 1);
    assert!(log(&job, "出错停下").contains("还没做完"));
    // with a backup model: it gets one go before the stop
    let dir = crate::db::tests::temp_dir("pub2md-stop-backup");
    let (mut job, blocks) = job_for(&dir, text, Steps::Clean);
    job.chunks = vec![new_chunk(&job, &blocks, Chunk { start: 1, end: 3, part: Part::Body, article: 1, note: String::new() })];
    job.planned = true;
    let mut m = models(1);
    m.backup = Some(Route { model: "local:backup".into(), name: "备用".into(), ..mock(32_768) });
    assert!(run_mock(&dir, &mut job, &blocks, m).is_err());
    assert_eq!(job.chunks[0].requests, 4);
    assert!(job.chunks[0].notes[2].contains("改用备用模型 备用"), "{:?}", job.chunks[0].notes);
}

/// A PDF and two photos through every step but the routes (mock Mathpix, mock models).
#[test]
fn files_through_every_step() {
    let dir = crate::db::tests::temp_dir("pub2md-e2e");
    let paper = dir.join("paper.pdf");
    std::fs::write(&paper, pdf::tests::sample_pdf(&["Introduction to the topic.", "Results are good.", "We conclude here."])).unwrap();
    // a photo big enough to be an image of its own in the packed PDF (a 1 × 1 one is drawn inline)
    let png = dir.join("b.png");
    std::fs::write(&png, pdf::open(&pdf::tests::sample_pdf(&["photo"])).unwrap().render(1, engine_pdf::ImageFormat::Png, 200).unwrap().bytes).unwrap();
    for (sources, kind) in [(vec![paper.clone()], Kind::Pdf), (vec![png.clone(), png.clone()], Kind::Images)] {
        let folder = dir.join(format!("out-{kind:?}"));
        std::fs::create_dir_all(work_dir(&folder)).unwrap();
        let mut job = Job { name: "e2e".into(), sources: sources.iter().map(|p| p.display().to_string()).collect(), kind: Some(kind), steps: Steps::Translate, skip: Settings::default().skip, ..Default::default() };
        tauri::async_runtime::block_on(async {
            extract(&Report::none(), &folder, &mut job, Extraction { mathpix: simulated(&dir), earlier: None, cancel: Cancel::new() }).await.unwrap();
            assert!(job.extracted && folder.join(ORIGINAL).is_file() && folder.join(RAW_ZIP).is_file());
            assert_eq!(job.pages, if kind == Kind::Pdf { 3 } else { 2 });
            job.rendered = render(&Report::none(), &folder, &job, &Cancel::new()).await.unwrap();
            assert_eq!(job.rendered, job.pages);
        });
        let text = std::fs::read_to_string(folder.join(ORIGINAL)).unwrap();
        let blocks = Arc::new(mmd::blocks(&text).0);
        let names = run_mock(&folder, &mut job, &blocks, models(4)).unwrap();
        let out = std::fs::read_to_string(folder.join(&names[1])).unwrap();
        if kind == Kind::Pdf {
            assert!(out.contains("Introduction to the topic.") && out.contains("We conclude here."), "{out}");
            assert!(std::fs::read_to_string(folder.join(&names[0])).unwrap().contains("译 译 译 译."));
        } else {
            assert!(out.contains("模拟识别：第 1 页是图片") && out.contains("第 2 页是图片"), "{out}");
        }
        assert!(work_dir(&folder).join("pages").join(pdf::page_name(1)).is_file());
    }
    // the same files again: the earlier Mathpix result is used, nothing is uploaded
    let folder = dir.join("again");
    std::fs::create_dir_all(work_dir(&folder)).unwrap();
    let mut job = Job { name: "again".into(), sources: vec![paper.display().to_string()], kind: Some(Kind::Pdf), ..Default::default() };
    let earlier = dir.join("out-Pdf").join(RAW_ZIP);
    tauri::async_runtime::block_on(extract(&Report::none(), &folder, &mut job, Extraction { mathpix: simulated(&dir), cancel: Cancel::new(), earlier: Some(Earlier { zip: earlier, extracted: "2026-10-20".into(), images: vec![("a.jpg".into(), "https://cdn.mathpix.com/cropped/a.jpg".into())] }) })).unwrap();
    assert!(job.reused && job.events.iter().any(|e| e.contains("用了上次的 Mathpix 结果")));
    assert_eq!((job.extracted_on.as_str(), job.images.len()), ("2026-10-20", 1));
    assert!(std::fs::read_to_string(folder.join(ORIGINAL)).unwrap().contains("We conclude here."));
}

#[test]
fn another_format_with_the_mock() {
    let dir = crate::db::tests::temp_dir("pub2md-convert");
    let text = "\\section*{标题}\n\n正文 \\(x^2\\)。\n\n![](assets/a.jpg)\n\n\\includegraphics[max width=\\textwidth]{figure.png}\n\n![](https://example.com/b.png)";
    std::fs::write(dir.join("译文.mmd"), text).unwrap();
    let (sent, left) = linked(text, &[("a.jpg".into(), "https://cdn.mathpix.com/cropped/a.jpg?x=1".into())]);
    assert!(sent.contains("![](https://cdn.mathpix.com/cropped/a.jpg?x=1)") && sent.contains("(https://example.com/b.png)") && !sent.contains("figure.png") && left == 1, "{sent}");
    // options with braces in them: the target is after them
    let figure = "\\begin{figure}\n\\includegraphics[alt={},max width=\\textwidth]{assets/c.jpg}\n\\caption{说明}\n\\end{figure}";
    let (sent, left) = linked(figure, &[("c.jpg".into(), "https://cdn.mathpix.com/cropped/c.jpg?x=1".into())]);
    assert_eq!((sent.as_str(), left), ("\\begin{figure}\n\\includegraphics[alt={},max width=\\textwidth]{https://cdn.mathpix.com/cropped/c.jpg?x=1}\n\\caption{说明}\n\\end{figure}", 0));
    let (sent, left) = linked(figure, &[]);
    assert!(!sent.contains("includegraphics") && !sent.contains("max width") && sent.contains("\\caption{说明}") && left == 1, "{sent}");
    let mut job = Job { formats: vec![Format::Docx, Format::Pdf, Format::Latex, Format::Html], images: vec![("a.jpg".into(), "https://cdn.mathpix.com/cropped/a.jpg?x=1".into())], extracted_on: clock("%Y-%m-%d"), ..Default::default() };
    let made = tauri::async_runtime::block_on(convert(&Report::none(), &dir, &mut job, &simulated(&dir), &["译文.mmd".to_string()], &Cancel::new()));
    assert_eq!(made, ["译文.docx", "译文.pdf", "译文.tex.zip", "译文.html.zip"]);
    let head = |f: &str| std::fs::read(dir.join(f)).unwrap()[..4].to_vec();
    assert_eq!((head("译文.docx"), head("译文.pdf"), head("译文.html.zip")), (b"PK\x03\x04".to_vec(), b"%PDF".to_vec(), b"PK\x03\x04".to_vec()));
    assert!(job.converted && job.convert_notes.len() == 1 && job.convert_notes[0].contains("1 张图没放进去（不是 Mathpix 识别出的图"));
    // older than 30 days: Mathpix's links are gone, its images stay out too
    let mut old = Job { formats: vec![Format::Docx], images: job.images.clone(), extracted_on: "2026-01-01".into(), ..Default::default() };
    tauri::async_runtime::block_on(convert(&Report::none(), &dir, &mut old, &simulated(&dir), &["译文.mmd".to_string()], &Cancel::new()));
    assert!(old.convert_notes[0].contains("2 张图没放进去（提取已超过 30 天"), "{:?}", old.convert_notes);
    assert!(log(&job, "完成").contains("- 另存为：Word、PDF、LaTeX、HTML") && log(&job, "完成").contains("## 另存为"));
}

/// The engine asks a failed format once more; Pomelo adds no retry of its own: two submissions at most.
#[test]
fn a_format_mathpix_fails_on_is_asked_once_more() {
    let dir = crate::db::tests::temp_dir("pub2md-convert-again");
    std::fs::write(dir.join("译文.mmd"), "正文。").unwrap();
    let ok = |body: &[u8]| Ok(mathpix::Response { status: 200, body: body.to_vec(), retry_after: None });
    let run = |script: Vec<Result<mathpix::Response, mathpix::TransportError>>| {
        let fake = Arc::new(mathpix::FakeTransport::scripted(script));
        let m = Mathpix::with(mathpix::Keys::new("id", "key"), mathpix::Options { transport: fake.clone(), ledger: mathpix::spend::Ledger::Off, convert_retry_after: Duration::from_millis(1), ..mathpix::Options::default() });
        let mut job = Job { formats: vec![Format::Docx], extracted_on: clock("%Y-%m-%d"), ..Default::default() };
        let made = tauri::async_runtime::block_on(convert(&Report::none(), &dir, &mut job, &m, &["译文.mmd".to_string()], &Cancel::new()));
        (made, job.convert_notes.len(), fake.requests().iter().filter(|r| r.method == mathpix::Method::Post).count())
    };
    let failed = br#"{"status":"completed","conversion_status":{"docx":{"status":"error"}}}"#;
    let second_goes = run(vec![ok(br#"{"conversion_id":"c-1"}"#), ok(failed), ok(br#"{"conversion_id":"c-2"}"#), ok(br#"{"status":"completed","conversion_status":{"docx":{"status":"completed"}}}"#), ok(b"PK\x03\x04docx")]);
    assert_eq!(second_goes, (vec!["译文.docx".to_string()], 0, 2));
    let both_fail = run(vec![ok(br#"{"conversion_id":"c-1"}"#), ok(failed), ok(br#"{"conversion_id":"c-2"}"#), ok(failed)]);
    assert_eq!(both_fail, (vec![], 1, 2));
}

#[test]
fn preview_inlines_the_images() {
    let dir = crate::db::tests::temp_dir("pub2md-preview");
    std::fs::create_dir_all(dir.join(ASSETS)).unwrap();
    std::fs::write(dir.join(ASSETS).join("a.jpg"), b"jpgdata").unwrap();
    let t = inline_images("![](assets/a.jpg) \\includegraphics{assets/a.jpg} ![](assets/gone.png) ![](assets/../x.jpg)", &dir);
    assert_eq!(t.matches("data:image/jpeg;base64,anBnZGF0YQ==").count(), 2, "{t}");
    assert!(t.contains("(assets/gone.png)") && t.contains("(assets/../x.jpg)"));
}

#[test]
fn prompts_shown_follow_the_settings() {
    let who = |s: &Settings| prompts_shown(s, true, &prompts::Parts::default()).into_iter().map(|(w, _)| w).collect::<Vec<_>>();
    let s = Settings::default();
    assert_eq!(who(&s), ["Worker · 整理", "Worker · 翻译", "Supervisor · 审定切块", "Supervisor · 术语表", "Supervisor · 出错排查", "Supervisor · 通读"]);
    assert_eq!(who(&Settings { steps: Steps::Clean, refine: true, ..s.clone() }), ["Worker · 整理", "Supervisor · 审定切块", "Supervisor · 出错排查", "Supervisor · 精修"]);
    assert!(who(&Settings { steps: Steps::Extract, ..s.clone() }).is_empty());
    let shown = prompts_shown(&Settings { prompt: "人名保留英文".into(), ..s }, false, &prompts::Parts::default());
    assert!(shown.iter().all(|(_, t)| !t.starts_with("【")) && shown[1].1.contains("人名保留英文") && shown[3].1.contains("这次不联网"));
}

/// Pub2MD with the real Mathpix and real cloud models (ask first: Mathpix charges by the page):
///   POMELO_MATHPIX_KEY_FILE=<App ID on the first line, App Key on the second>
///   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_SERVICE=…] [POMELO_CLOUD_MODEL=…] [POMELO_CLOUD_THINK=always|never]  (the Worker;
///     always: a model that can't stop thinking, GLM-5.3 on OpenRouter)
///   [POMELO_SUP_KEY_FILE=… POMELO_SUP_SERVICE=… POMELO_SUP_MODEL=… POMELO_SUP_THINK=…]  (the Supervisor; else the Worker's)
///   [POMELO_BACKUP_KEY_FILE=… POMELO_BACKUP_SERVICE=… POMELO_BACKUP_MODEL=…]  (the backup for a content check; none without)
///   POMELO_PUB2MD_FILE=<a PDF / Word file / image / text file; images joined by | make one document> [POMELO_PUB2MD_OUT=<folder>]
///   [POMELO_PARALLEL=4] [POMELO_STEPS=extract|clean|translate] [POMELO_REFINE=1] [POMELO_WEB=0|1]
///   [POMELO_LANG=enzh|hant|hans (简体 → 繁体 / 繁体 → 简体)] [POMELO_STYLE=news…] [POMELO_DOMAIN=cs…]
///   [POMELO_WORKER_LEVEL=…] [POMELO_SUP_LEVEL=off|low|medium|high (else 关 / 高)] [POMELO_FORMATS=docx,pdf,tex,html (另存为, by Mathpix)]
///   [POMELO_PUB2MD_EARLIER=<an earlier output folder of the same file: its Mathpix result, nothing uploaded>]
///   [POMELO_PUB2MD_RESUME=<a stopped run's document folder: 继续 from where it stopped, with the models given here>]
///   cargo test real_pub2md -- --ignored --nocapture
/// Leaves the results and the work log in the folder (a temp one by default) and prints where, the requests,
/// the time and each model's tokens (用量).
/// Mathpix's real service, each request printed (its path and how the answer starts; never the keys).
struct Logged(mathpix::UreqTransport);

impl mathpix::Transport for Logged {
    fn send(&self, r: mathpix::Request<'_>) -> Result<mathpix::Response, mathpix::TransportError> {
        let (method, path) = (r.method, r.path.to_string());
        let out = self.0.send(r);
        match &out {
            Ok(a) => {
                // JSON without the account's ids; files by their size
                let shown = match serde_json::from_slice::<serde_json::Value>(&a.body) {
                    Ok(mut v) => {
                        if let Some(o) = v.as_object_mut() {
                            o.retain(|k, _| !k.ends_with("_id") || k == "pdf_id" || k == "conversion_id");
                        }
                        crate::youzi::data::clip(&v.to_string(), 200)
                    }
                    Err(_) => format!("({} bytes)", a.body.len()),
                };
                eprintln!("[mathpix] {method:?} {path} → {} {shown}", a.status)
            }
            Err(e) => eprintln!("[mathpix] {method:?} {path} → {e:?}"),
        }
        out
    }
    fn is_simulated(&self) -> bool {
        false
    }
}

#[test]
#[ignore]
fn real_pub2md() {
    let (Some((target, window)), Ok(file)) = (crate::youzi::chat::tests::cloud_target(), std::env::var("POMELO_PUB2MD_FILE")) else {
        eprintln!("needs POMELO_CLOUD_KEY_FILE and POMELO_PUB2MD_FILE (and POMELO_MATHPIX_KEY_FILE but for a text file)");
        return;
    };
    let keys = std::env::var("POMELO_MATHPIX_KEY_FILE").ok().map(|f| {
        let lines: Vec<String> = std::fs::read_to_string(f).expect("the Mathpix key file").lines().map(|l| l.trim().rsplit('=').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).collect();
        mathpix::Keys::new(lines[0].clone(), lines[1].clone())
    });
    // real uploads go into the ledger shared by every app (money really spent); no key file: the simulated one.
    // POMELO_MATHPIX_LOG=1: each request's path and the start of its answer
    let transport: Arc<dyn mathpix::Transport> = if std::env::var("POMELO_MATHPIX_LOG").as_deref() == Ok("1") { Arc::new(Logged(mathpix::UreqTransport::default())) } else { Arc::new(mathpix::UreqTransport::default()) };
    let mathpix = match keys {
        Some(k) => Mathpix::with(k, mathpix::Options { app: "Pomelo（测试）".into(), transport, ..mathpix::Options::default() }),
        None => Mathpix::with(mathpix::Keys::new("mock-id", "mock-key"), mathpix::Options { transport: Arc::new(mathpix::FakeTransport::echo()), ledger: mathpix::spend::Ledger::Off, ..mathpix::Options::default() }),
    };
    let api = |t: &Target| match t {
        Target::Cloud { model, .. } => format!("{:?} {}", model.service, model.api_model),
        _ => "mock".into(),
    };
    let (worker, sup, backup) = real_routes(target, window);
    let paths: Vec<PathBuf> = file.split('|').map(PathBuf::from).collect();
    let base = std::env::var("POMELO_PUB2MD_OUT").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("pomelo-pub2md-real"));
    // 继续: a stopped run's folder goes on where it stopped, as the page's button does
    let resume = std::env::var("POMELO_PUB2MD_RESUME").ok().map(PathBuf::from);
    let folder = resume.clone().unwrap_or_else(|| unique_dir(&base, &source::name_of(&paths)));
    std::fs::create_dir_all(work_dir(&folder)).unwrap();
    let kind = source::kind_of(&paths);
    let steps = match std::env::var("POMELO_STEPS").as_deref() {
        Ok("extract") => Steps::Extract,
        Ok("clean") => Steps::Clean,
        _ => Steps::Translate,
    };
    let d = Settings::default();
    let web = std::env::var("POMELO_WEB").ok().map(|v| v == "1");
    let lang = match std::env::var("POMELO_LANG").as_deref() {
        Ok("hant") => Lang::ZhHant,
        Ok("hans") => Lang::HantZh,
        _ => Lang::EnZh,
    };
    let formats: Vec<Format> = std::env::var("POMELO_FORMATS").unwrap_or_default().split(',').map(str::trim).filter(|f| !f.is_empty()).filter_map(|f| [Format::Docx, Format::Pdf, Format::Latex, Format::Html].into_iter().find(|x| x.key().starts_with(f))).collect();
    let var = |v: &str, or: String| std::env::var(v).unwrap_or(or);
    let mut job = Job { name: source::name_of(&paths), sources: paths.iter().map(|p| p.display().to_string()).collect(), kind: Some(kind), steps, lang, formats, started: clock("%Y-%m-%d %H:%M"), style: var("POMELO_STYLE", d.style), domains: std::env::var("POMELO_DOMAIN").map(|v| v.split(',').map(|d| d.trim().to_string()).collect()).unwrap_or(d.domains), skip: d.skip, web, refine: std::env::var("POMELO_REFINE").as_deref() == Ok("1"), ..Default::default() };
    if resume.is_some() {
        job = load_job(&folder).unwrap();
        event(&mut job, "继续");
    }
    let (wl, sl) = (level_var("POMELO_WORKER_LEVEL", Level::off()), level_var("POMELO_SUP_LEVEL", Level::word("high")));
    job.models = format!("Worker：{}（{}）　Supervisor：{}（{}）{}", api(&worker.target), wl.name(), api(&sup.target), sl.name(), backup.as_ref().map_or(String::new(), |b| format!("　备用：{}", api(&b.target))));
    let parallel = std::env::var("POMELO_PARALLEL").ok().and_then(|p| p.parse().ok()).unwrap_or(4);
    let say = Report(Arc::new(|c| {
        if let Change::Step(s) = c {
            eprintln!("[pub2md] {s}");
        }
    }));
    let started = Instant::now();
    let m = Models { worker, sup, wl, sl, parallel, backup, parts: Default::default() };
    let result: Result<Vec<String>, String> = tauri::async_runtime::block_on(async {
        if kind == Kind::Text && !job.extracted {
            take_text(&folder, &mut job)?;
        } else if !job.extracted {
            let earlier = std::env::var("POMELO_PUB2MD_EARLIER").ok().map(|f| {
                // its downloaded text too (with Mathpix's links), as a first run has it
                let _ = std::fs::create_dir_all(work_dir(&folder).join("mathpix"));
                let _ = std::fs::copy(work_dir(Path::new(&f)).join("mathpix/extraction.mmd"), work_dir(&folder).join("mathpix/extraction.mmd"));
                Earlier { zip: PathBuf::from(f).join(RAW_ZIP), extracted: clock("%Y-%m-%d"), images: vec![] }
            });
            extract(&say, &folder, &mut job, Extraction { mathpix: mathpix.clone(), earlier, cancel: Cancel::new() }).await?;
            if steps == Steps::Extract {
                // 另存为 the 原文 as the page does
                return Ok(if job.formats.is_empty() { vec![] } else { convert(&say, &folder, &mut job, &mathpix, &[ORIGINAL.to_string()], &Cancel::new()).await });
            }
            if kind != Kind::Word {
                job.rendered = render(&say, &folder, &job, &Cancel::new()).await.unwrap_or(0);
            }
        }
        let text = std::fs::read_to_string(original(&folder, &job)).map_err(|e| e.to_string())?;
        let blocks = Arc::new(mmd::blocks(&text).0);
        let mut set = JoinSet::new();
        if needs_terms(&job) && job.terms.is_none() {
            let lookup = search::lookup(job.web, &m.sup, None);
            eprintln!("[pub2md] 术语表：{lookup:?}");
            set.spawn(terms_task(&job, &text, &m, lookup));
            job.supervisor_requests += 1;
        }
        if !job.planned {
            plan(&say, &folder, &mut job, &blocks, &m).await?;
        }
        work(&say, &folder, &mut job, &blocks, &m, set).await?;
        if job.steps == Steps::Translate && !job.read_through {
            read_through(&say, &folder, &mut job, &m).await?;
        }
        let mut written = assemble(&folder, &job)?;
        if !job.formats.is_empty() {
            let results: Vec<String> = written.iter().filter(|f| *f != TERMS_FILE && (f.ends_with(".mmd") || f.ends_with(".md"))).cloned().collect();
            written.extend(convert(&say, &folder, &mut job, &mathpix, &results, &Cancel::new()).await);
        }
        Ok(written)
    });
    job.elapsed += started.elapsed().as_secs();
    let how = match &result {
        Ok(_) => "完成".to_string(),
        Err(e) => format!("出错停下：{e}"),
    };
    let _ = save(&folder, &job);
    std::fs::write(folder.join(LOG), log(&job, &how)).unwrap();
    eprintln!("[pub2md] {how}；{} 块；请求 Worker {} · Supervisor {}；用时 {}\n[pub2md] {}", job.chunks.len(), job.worker_requests, job.supervisor_requests, duration(job.elapsed), folder.display());
    for (route, n, prompt, completion) in USED.lock().unwrap().iter() {
        eprintln!("[pub2md] 用量 {route}：{n} 次，输入 {prompt}，输出 {completion}");
    }
}

fn level_var(var: &str, or: Level) -> Level {
    std::env::var(var).map_or(or, Level)
}

/// The Worker's route, the Supervisor's (POMELO_SUP_KEY_FILE / _SERVICE / _MODEL, else the Worker's)
/// and the backup (POMELO_BACKUP_…, none without its key file).
fn real_routes(target: Target, window: i64) -> (Route, Route, Option<Route>) {
    let route = |t: Target, window: i64, name: &str| {
        let think = if let Target::Cloud { model, .. } = &t { model.thinking } else { crate::youzi::cloud::Think::Switch };
        Route { target: t, model: format!("cloud:{name}"), name: name.into(), window, think, level: crate::youzi::cloud::Level::on() }
    };
    // cloud_target with POMELO_<who>_… in place of POMELO_CLOUD_…
    let target_of = |who: &str| {
        let mut vars = vec![];
        for (own, var) in [("KEY_FILE", "POMELO_CLOUD_KEY_FILE"), ("SERVICE", "POMELO_CLOUD_SERVICE"), ("MODEL", "POMELO_CLOUD_MODEL"), ("THINK", "POMELO_CLOUD_THINK")] {
            if let Ok(v) = std::env::var(format!("POMELO_{who}_{own}")) {
                vars.push((var, std::env::var(var).ok()));
                std::env::set_var(var, v);
            }
        }
        let t = crate::youzi::chat::tests::cloud_target().unwrap();
        for (var, old) in vars {
            match old {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
        }
        t
    };
    let (t, w) = target_of("SUP");
    let backup = std::env::var("POMELO_BACKUP_KEY_FILE").is_ok().then(|| target_of("BACKUP")).map(|(t, w)| route(t, w, "备用"));
    (route(target, window, "Worker"), route(t, w, "Supervisor"), backup)
}

/// What the Supervisor really answers to the term list and to a failed check (raw: reasoning size,
/// the reply, why it ended), on an earlier run's 原文.mmd; no Mathpix.
///   POMELO_PUB2MD_MMD=<原文.mmd> POMELO_CLOUD_KEY_FILE=… POMELO_SUP_…=… [POMELO_PROBE=terms|fix|plan|read|search] [POMELO_PROBE_PAGES=<.pub2md/pages>] [POMELO_SUP_LEVEL=off|low|medium|high]
///   (search: the term list through search::ask, the Supervisor's service searching)
#[test]
#[ignore]
fn real_pub2md_probe() {
    let (Some((target, window)), Ok(file)) = (crate::youzi::chat::tests::cloud_target(), std::env::var("POMELO_PUB2MD_MMD")) else { return };
    let (_, sup, _) = real_routes(target, window);
    let level = level_var("POMELO_SUP_LEVEL", Level::word("high"));
    let text = std::fs::read_to_string(&file).unwrap();
    let blocks = mmd::blocks(&text).0;
    let job = Job { name: "probe".into(), steps: Steps::Translate, ..Default::default() };
    let (from, to) = job.lang.says();
    let mut asks = vec![];
    let probe = std::env::var("POMELO_PROBE").unwrap_or_default();
    if probe == "search" {
        // the term list as the job asks it, looking up with the Supervisor's own search
        let level = terms_level(&level);
        let system = prompts::terms_system(prompts::TERMS_PART, from, to, &wishes(&job), true);
        let user = prompts::terms_message(&job.name, &fit(&text, 20_000).0, false);
        let started = Instant::now();
        let r = tauri::async_runtime::block_on(search::ask(&sup, &level, &system, &user, reply_room(&sup, 8000, &level), &Lookup::Native));
        eprintln!("[probe] 术语表（联网）：用时 {} 秒，{}", started.elapsed().as_secs(), r.as_ref().map_or_else(|e| format!("出错：{e}"), |(t, how)| format!("{how}，回答 {} 字，读出 {} 条", t.chars().count(), terms_in(t).map_or(0, |(t, _)| t.len()))));
        if let Ok((t, _)) = r {
            eprintln!("[probe] 回答：\n{t}\n[probe] ——");
        }
        return;
    }
    if probe == "plan" {
        let parts = mmd::parts(&blocks);
        let budget = Budget::for_window(window, TARGET);
        let draft = chunk::draft(&blocks, &parts, budget);
        let outline = chunk::outline(&blocks, &parts, &draft, true);
        asks.push(("审定切块", prompts::plan_system(prompts::PLAN_PART, budget.target, budget.max), prompts::plan_message("probe", mmd::blocks(&text).1, &outline, true), reply_room(&sup, 1500 + 150 * draft.len() as i64, &level), vec![], level.clone()));
    }
    if probe == "read" {
        // POMELO_PUB2MD_MMD is the translation here, its chunks marked ⟦第 k 块⟧
        asks.push(("通读", prompts::read_system(prompts::READ_PART), prompts::read_message("", &text, &check::leftovers(&text), &[]), reply_room(&sup, 4000, &level), vec![], level.clone()));
    }
    if probe.is_empty() || probe == "terms" {
        asks.push(("术语表", prompts::terms_system(prompts::TERMS_PART, from, to, &wishes(&job), false), prompts::terms_message(&job.name, &fit(&text, 20_000).0, false), reply_room(&sup, 8000, &terms_level(&level)), vec![], terms_level(&level)));
    }
    if probe.is_empty() || probe == "fix" {
        let c = Chunk { start: 0, end: blocks.len(), ..Default::default() };
        let plain = chunk::source_text(&blocks, &c, false);
        let output: String = blocks.iter().filter(|b| !b.text.contains("\\begin{tabular}")).map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n\n");
        let issues = check::said(&check::check(&plain, &output, false));
        let images: Vec<Image> = std::env::var("POMELO_PROBE_PAGES").map(|d| (1..=IMAGES_A_CHUNK).filter_map(|n| std::fs::read(PathBuf::from(&d).join(pdf::page_name(n))).ok()).map(|d| Image { media_type: "image/jpeg".into(), data: office::base64(&d) }).collect()).unwrap_or_default();
        asks.push(("排查", prompts::fix_system(prompts::FIX_PART, false, false), prompts::fix_message(1, 1, Part::Body, Some(&[]), &plain, &output, &issues), reply_room(&sup, 1200, &level), images, level.clone()));
    }
    tauri::async_runtime::block_on(async {
        for (what, system, user, max, images, level) in asks {
            let n = images.len();
            let mut msg = Msg::new("user", &user);
            msg.images = images;
            let started = Instant::now();
            let (mut reasoning, mut content, mut end, mut usage) = (0usize, String::new(), String::new(), (0, 0));
            let opts = Options { max_tokens: Some(max), thinking: Some(level.thinking()), effort: level.effort(), ..Default::default() };
            let r = provider::stream(sup.target.clone(), vec![Msg::new("system", &system), msg], opts, |e| match e {
                Event::Reasoning(t) => reasoning += t.chars().count(),
                Event::Content(t) => content.push_str(&t),
                Event::Finished(r) => end = r,
                Event::Usage { prompt, completion, .. } => usage = (prompt, completion),
                _ => {}
            })
            .await;
            eprintln!("[probe] {what}（{n} 张图）：max {max}，用时 {} 秒，结果 {r:?}，结束 {end}，用量 {usage:?}，思考 {reasoning} 字，回答 {} 字，能读出 JSON：{}", started.elapsed().as_secs(), content.chars().count(), chunk::json_in(&content).is_some());
            eprintln!("[probe] 回答：\n{content}\n[probe] ——");
        }
    });
}

/// What trim_neighbors takes off earlier real runs' 整理 results: POMELO_REPLAY=<folder of runs>
#[test]
#[ignore]
fn replay_neighbor_trim() {
    let Ok(dir) = std::env::var("POMELO_REPLAY") else { return };
    let mut folders = vec![];
    let mut stack = vec![PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.join(".pub2md/job.json").is_file() {
                folders.push(p.clone());
            }
            if p.is_dir() && !p.ends_with(".pub2md") {
                stack.push(p);
            }
        }
    }
    folders.sort();
    let (mut chunks, mut hits) = (0, 0);
    for f in &folders {
        let (Ok(job), Ok(text)) = (load_job(f), std::fs::read_to_string(f.join(ORIGINAL))) else { continue };
        let blocks = mmd::blocks(&text).0;
        for c in &job.chunks {
            let Ok(out) = std::fs::read_to_string(chunk_file(f, c.chunk.start, "out")) else { continue };
            if c.chunk.end > blocks.len() {
                continue;
            }
            chunks += 1;
            let (before, after) = neighbor_text(&blocks, &c.chunk);
            if let Some((kept, n)) = check::trim_neighbors(&chunk::source_text(&blocks, &c.chunk, false), &out, &before, &after) {
                hits += 1;
                let gone: Vec<String> = mmd::blocks(&out).0.into_iter().filter(|b| !kept.contains(&b.text)).map(|b| b.text.chars().take(90).collect::<String>().replace('\n', "⏎")).collect();
                eprintln!("[replay] {} · 从第 {} 块起：删 {n} 段\n    {}", f.file_name().unwrap().to_string_lossy(), c.chunk.start, gone.join("\n    "));
            }
        }
    }
    eprintln!("[replay] {} 份、{chunks} 块，{hits} 块会删", folders.len());
}

#[test]
fn articles_become_files_and_names_are_safe() {
    let dir = crate::db::tests::temp_dir("pub2md-articles");
    std::fs::create_dir_all(work_dir(&dir).join("chunks")).unwrap();
    let mut job = Job { md: true, steps: Steps::Clean, ..Default::default() };
    for (start, article, text) in [(0, 1, "A1"), (3, 1, "A2"), (5, 2, "B")] {
        std::fs::write(chunk_file(&dir, start, "out"), text).unwrap();
        job.chunks.push(ChunkJob { chunk: Chunk { start, end: start + 1, article, ..Default::default() }, ..Default::default() });
    }
    job.articles = vec![Article { article: 1, title: "On/Off: A Study".into() }];
    let names = assemble(&dir, &job).unwrap();
    assert_eq!(names, ["整理稿 1 · On-Off- A Study.md", "整理稿 2 · 第 2 篇.md"]);
    assert_eq!(std::fs::read_to_string(dir.join(&names[0])).unwrap(), "A1\n\nA2\n");
    assert_eq!(duration(3725), "1 小时 2 分");
    assert_eq!(safe_name("  .hidden "), "hidden");
    assert!(fit("abcdefgh".repeat(100).as_str(), 50).1);
    assert_eq!(terms_lines(&[Term { source: "Transformer".into(), target: "Transformer".into(), note: String::new() }, Term { source: "BLEU".into(), target: "BLEU 分数".into(), note: "指标".into() }], Some("the bleu score")), "- BLEU → BLEU 分数（指标）");
}
