//! Pub2MD step 1, 提取: Mathpix through engine-pdf (or an earlier result again), the files written for the user (rules: job.rs).

use super::*;

/// An earlier result of the same files (its zip still there).
pub(super) fn earlier(st: &AppState, fingerprint: &str, folder: &Path) -> Option<Earlier> {
    let recent = st.youzi.with_db(|c| Ok(super::super::load(c).recent)).ok()?;
    let me = folder.display().to_string();
    recent.into_iter().filter(|r| r.fingerprint == fingerprint && r.folder != me).map(|r| Earlier { zip: Path::new(&r.folder).join(RAW_ZIP), extracted: r.extracted, images: r.images }).find(|e| e.zip.is_file())
}

/// An earlier Mathpix result: its zip, when it was made and its images' links.
pub struct Earlier {
    pub zip: PathBuf,
    pub extracted: String,
    pub images: Vec<(String, String)>,
}

/// Mathpix as this run of Pomelo has it: engine-pdf's client (the shared ledger, as 「Pomelo」) or its simulated
/// one (mock), with the keys and what 提取 asks for.
#[derive(Clone)]
pub struct Mathpix {
    pub keys: mathpix::Keys,
    pub options: mathpix::Options,
}

impl Mathpix {
    pub fn of(st: &AppState) -> Result<Mathpix, String> {
        let keys = match st.youzi.mode {
            Mode::Mock => mathpix::Keys::new("mock-id", "mock-key"),
            Mode::Real => {
                let read = |a: &str| st.youzi.keys.read(a).map_err(|_| "先填上 Mathpix 的 App ID 和 App Key".to_string());
                mathpix::Keys::new(read(skills::enginekit::ID_ACCOUNT)?, read(skills::enginekit::KEY_ACCOUNT)?)
            }
        };
        Ok(Mathpix::with(keys, skills::enginekit::options(st.youzi.mode, &st.paths.root)))
    }

    /// 提取's settings: the .mmd.zip (text and cropped images), headers and footers kept (整理 decides), an hour
    /// at most to wait.
    pub fn with(keys: mathpix::Keys, mut options: mathpix::Options) -> Mathpix {
        options.mmd_zip = true;
        options.extra.insert("include_page_info".into(), serde_json::json!(true));
        options.poll_interval = Duration::from_secs(3);
        options.max_wait = Duration::from_secs(3600);
        options.request_timeout = Duration::from_secs(600);
        Mathpix { keys, options }
    }

    fn simulated(&self) -> bool {
        self.options.transport.is_simulated()
    }
}

/// How to extract: through this Mathpix, an earlier result of the same files, stopped by `cancel`.
pub struct Extraction {
    pub mathpix: Mathpix,
    pub earlier: Option<Earlier>,
    pub cancel: Cancel,
}

/// Mathpix's own limit.
pub(super) const MAX_UPLOAD: usize = 1_000_000_000;

pub async fn extract(report: &Report, folder: &Path, job: &mut Job, how: Extraction) -> Result<(), String> {
    let mdir = work_dir(folder).join("mathpix");
    std::fs::create_dir_all(&mdir).map_err(|e| format!("没能写中间结果：{e}"))?;
    let zip_path = mdir.join("extraction.zip");
    let paths: Vec<PathBuf> = job.sources.iter().map(PathBuf::from).collect();
    let kind = job.kind.unwrap_or(Kind::Pdf);
    if !zip_path.is_file() && job.pdf_id.is_none() && job.submitted.is_none() && !job.reused {
        if let Some(prev) = how.earlier.as_ref() {
            std::fs::copy(&prev.zip, &zip_path).map_err(|e| format!("没能用上次的 Mathpix 结果：{e}"))?;
            job.reused = true;
            (job.extracted_on, job.images) = (prev.extracted.clone(), prev.images.clone());
            event(job, format!("文件和上次的一样，用了上次的 Mathpix 结果（{}）", prev.zip.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("")));
        }
    }
    if !zip_path.is_file() {
        if paths.iter().any(|p| !p.is_file()) {
            return Err("找不到原来的文件了".into());
        }
        report.step("准备上传…");
        let (k, p) = (kind, paths.clone());
        let (_, mime, data) = tauri::async_runtime::spawn_blocking(move || source::upload(k, &p)).await.map_err(|e| e.to_string())??;
        if kind == Kind::Images {
            std::fs::write(work_dir(folder).join("input.pdf"), &data).map_err(|e| format!("没能写中间结果：{e}"))?;
        }
        if data.len() > MAX_UPLOAD {
            return Err("文件超过了 Mathpix 的 1 GB 上限。".into());
        }
        let (text, zip) = mathpix_extract(report, folder, job, &how, kind, mime, data).await?;
        std::fs::write(&zip_path, &zip).map_err(|e| format!("没能写中间结果：{e}"))?;
        std::fs::write(mdir.join("extraction.mmd"), &text).map_err(|e| format!("没能写中间结果：{e}"))?;
        job.extracted_on = clock("%Y-%m-%d");
    }
    let zip = std::fs::read(&zip_path).map_err(|_| "Mathpix 的结果不见了".to_string())?;
    let downloaded = std::fs::read_to_string(mdir.join("extraction.mmd")).ok();
    let (text, images, links) = unpack(&zip, downloaded)?;
    if !links.is_empty() {
        job.images = links;
    }
    if !images.is_empty() {
        let assets = folder.join(ASSETS);
        std::fs::create_dir_all(&assets).map_err(|e| format!("没能写附件：{e}"))?;
        for (name, data) in &images {
            std::fs::write(assets.join(name), data).map_err(|e| format!("没能写附件：{e}"))?;
        }
    }
    std::fs::write(folder.join(ORIGINAL), &text).map_err(|e| format!("没能写 原文.mmd：{e}"))?;
    std::fs::copy(&zip_path, folder.join(RAW_ZIP)).map_err(|e| format!("没能写 Mathpix 原始结果：{e}"))?;
    job.pages = mmd::blocks(&text).1;
    job.extracted = true;
    event(job, format!("提取完成：{} 页，{} 张图", job.pages, images.len()));
    save(folder, job)
}

/// What the engine said went wrong, in its words (never the service's own text or a key).
pub(super) fn said(e: &EngineError) -> String {
    match e {
        EngineError::Cancelled => "已停止".into(),
        EngineError::Locked => "这个 PDF 加了密，Mathpix 读不了。先去掉密码再放进来。".into(),
        EngineError::NotPdf | EngineError::Damaged => "PDF 文件已损坏，无法读取".into(),
        e => e.to_string(),
    }
}

/// Upload (once: the `Submitted` is saved at once, from the blocking thread too, so a 停止 mid-upload keeps it),
/// wait, download. Returns the text and the .mmd.zip.
pub(super) async fn mathpix_extract(report: &Report, folder: &Path, job: &mut Job, how: &Extraction, kind: Kind, mime: &'static str, data: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    let m = &how.mathpix;
    let blocking = |e: tauri::Error| e.to_string();
    // an upload of before 1.2: its own pdf_id, the whole file
    if job.submitted.is_none() {
        if let Some(id) = job.pdf_id.clone() {
            let pages = if kind == Kind::Word { None } else { Some(pdf::page_count(&data)? as u32) };
            job.submitted = Some(Submitted::uploaded(&id, pages, &m.options).map_err(|e| said(&e))?);
            event(job, "接着等 1.2 以前上传的那一次");
            save(folder, job)?;
        }
    }
    for attempt in 0..2 {
        if job.submitted.is_none() {
            upload(report, folder, job, how, kind, mime, &data).await?;
        }
        let mut submitted = job.submitted.clone().ok_or("没有上传")?;
        let (o, k, c, r) = (m.options.clone(), m.keys.clone(), how.cancel.clone(), report.clone());
        let waited = tauri::async_runtime::spawn_blocking(move || {
            let shown = |p: mathpix::Progress| {
                let pages = match (p.num_pages_completed, p.num_pages) {
                    (Some(d), Some(n)) => format!(" {d}/{n} 页"),
                    _ => String::new(),
                };
                r.step(&format!("Mathpix 识别中{pages}"));
            };
            mathpix::wait(&mut submitted, &k, &o, &c, &shown).map(|()| submitted)
        })
        .await
        .map_err(blocking)?;
        let submitted = match waited {
            Ok(s) => s,
            // the mock after the app was reopened: its simulated service forgot the job; uploaded again (nothing paid)
            Err(f) if attempt == 0 && m.simulated() && matches!(&f.error, EngineError::Mathpix(e) if e.kind == MathpixErrorKind::ResultMissing) => {
                job.submitted = None;
                continue;
            }
            Err(f) if matches!(f.error, EngineError::Mathpix(ref e) if e.kind == MathpixErrorKind::Timeout) => return Err("Mathpix 一个小时还没识别完，过一会儿点「继续」再看".into()),
            Err(f) => return Err(said(&f.error)),
        };
        job.submitted = Some(submitted.clone());
        save(folder, job)?;
        report.step("从 Mathpix 下载结果…");
        let (o, k, c) = (m.options.clone(), m.keys.clone(), how.cancel.clone());
        let got = tauri::async_runtime::spawn_blocking(move || mathpix::fetch(&submitted, &k, &o, &c)).await.map_err(blocking)?.map_err(|f| match f.error {
            EngineError::Mathpix(ref e) if matches!(e.kind, MathpixErrorKind::Timeout | MathpixErrorKind::ResultMissing) => "Mathpix 的结果一直没准备好，过一会儿点「继续」再试".to_string(),
            e => said(&e),
        })?;
        let zip = got.mmd_zip.ok_or("Mathpix 的结果里没有压缩包")?;
        event(job, format!("从 Mathpix 下载了结果（{} 页）", job.submitted.as_ref().and_then(Submitted::num_pages).map_or("?".into(), |n| n.to_string())));
        return Ok((got.mmd, zip));
    }
    Err("Mathpix 没能识别这个文件".into())
}

/// The quote and the engine's spend rule; past it, the document stops here until 「上传」. Then the upload, its
/// `Submitted` saved at once.
pub(super) async fn upload(report: &Report, folder: &Path, job: &mut Job, how: &Extraction, kind: Kind, mime: &'static str, data: &[u8]) -> Result<(), String> {
    let m = &how.mathpix;
    let price = m.options.price_per_page;
    let pages = match kind {
        Kind::Word => source::word_pages(data),
        _ => Some(pdf::page_count(data)? as u32),
    };
    let usd = pages.map(|n| f64::from(n) * price);
    if !job.approved {
        if let Some(why) = m.options.book().approval(usd) {
            let what = match (pages, usd) {
                (Some(n), Some(usd)) => format!("要送 Mathpix 识别 {n} 页，预计 ${usd:.3}。"),
                _ => "要送 Mathpix 识别这份 Word，页数传上去才知道。".into(),
            };
            let text = format!("{what}{why}");
            job.confirm = Some(text.clone());
            event(job, format!("停在上传前：{text}"));
            save(folder, job)?;
            return Err(text);
        }
    }
    report.step("上传到 Mathpix…");
    let (o, k, c, d, dir, mut saved) = (m.options.clone(), m.keys.clone(), how.cancel.clone(), data.to_vec(), folder.to_path_buf(), job.clone());
    let done = tauri::async_runtime::spawn_blocking(move || -> Result<Job, String> {
        let submitted = if kind == Kind::Word {
            mathpix::submit_file(&d, mime, pages, &k, &o, &c)
        } else {
            let doc = pdf::open(&d)?;
            let all: Vec<u32> = (1..=doc.page_count()).collect();
            let quote = mathpix::quote_with_options(&doc, &all, &o).map_err(|e| said(&e))?;
            mathpix::submit(&doc, &quote, &k, &o, &c)
        }
        .map_err(|f| said(&f.error))?;
        saved.submitted = Some(submitted);
        saved.confirm = None;
        event(&mut saved, "上传到了 Mathpix");
        save(&dir, &saved)?;
        Ok(saved)
    })
    .await
    .map_err(|e| e.to_string())??;
    *job = done;
    Ok(())
}

/// 「上传」 for a document the spend rule stopped: it goes on from there (and uploads).
pub fn approve(folder: &Path) -> Result<(), String> {
    let mut job = load_job(folder)?;
    job.approved = true;
    job.confirm = None;
    event(&mut job, "点了「上传」");
    save(folder, &job)
}

pub(super) const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "tif", "tiff"];

/// The text (`downloaded`, else the zip's) with its images pointed at assets/, the images (name, bytes) and
/// Mathpix's links of those that had one (name, link).
pub fn unpack(zip: &[u8], downloaded: Option<String>) -> Result<(String, Vec<(String, Vec<u8>)>, Vec<(String, String)>), String> {
    let bad = || "Mathpix 的结果（zip）打不开".to_string();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|_| bad())?;
    let mut images: Vec<(String, String, Vec<u8>)> = vec![];
    let mut texts: Vec<(String, String)> = vec![];
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|_| bad())?;
        if f.is_dir() {
            continue;
        }
        total += f.size();
        if total > 2_000_000_000 {
            return Err("Mathpix 的结果太大了".into());
        }
        let path = f.name().map_err(|_| bad())?.to_string();
        let base = path.rsplit('/').next().unwrap_or("").to_string();
        let ext = base.rsplit('.').next().unwrap_or("").to_lowercase();
        let mut data = vec![];
        f.read_to_end(&mut data).map_err(|_| bad())?;
        if IMAGE_EXTS.contains(&ext.as_str()) && !base.starts_with('.') {
            let mut name = base.clone();
            let mut n = 2;
            while images.iter().any(|(_, x, _)| *x == name) {
                name = format!("{n}-{base}");
                n += 1;
            }
            images.push((path, name, data));
        } else if ext == "mmd" || ext == "md" {
            texts.push((ext, String::from_utf8_lossy(&data).into_owned()));
        }
    }
    texts.sort_by_key(|(e, _)| e != "mmd");
    let text = downloaded.filter(|t| !t.trim().is_empty()).or_else(|| texts.into_iter().next().map(|(_, t)| t)).ok_or("Mathpix 的结果里没有文字")?;
    let (text, links) = relink(&text, &images);
    Ok((text, images.into_iter().map(|(_, n, d)| (n, d)).collect(), links))
}

/// Image links (Mathpix's CDN, paths inside the zip) pointed at assets/ when the image is there; the CDN
/// links taken (assets/ name, link).
pub(super) fn relink(text: &str, images: &[(String, String, Vec<u8>)]) -> (String, Vec<(String, String)>) {
    let mut out = String::with_capacity(text.len());
    let mut links: Vec<(String, String)> = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("https://cdn.mathpix.com/") {
        out.push_str(&rest[..i]);
        let end = rest[i..].find(|c: char| c.is_whitespace() || ")}\"'<>]".contains(c)).map_or(rest.len(), |e| i + e);
        let url = &rest[i..end];
        let base = url.split('?').next().unwrap_or(url).rsplit('/').next().unwrap_or("");
        let cropped = cropped_name(url);
        match images.iter().find(|(p, _, _)| p.rsplit('/').next().is_some_and(|b| b == base || Some(b) == cropped.as_deref())) {
            Some((_, name, _)) => {
                out.push_str(&format!("{ASSETS}/{name}"));
                if !links.iter().any(|(n, _)| n == name) {
                    links.push((name.clone(), url.to_string()));
                }
            }
            None => out.push_str(url),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    for (path, name, _) in images {
        let inner = path.split_once('/').map_or(path.as_str(), |(_, r)| r);
        // the zip's own text says ./images/<name>
        for p in [path.to_string(), inner.to_string(), format!("./{path}"), format!("./{inner}")] {
            if p != format!("{ASSETS}/{name}") {
                out = out.replace(&format!("({p})"), &format!("({ASSETS}/{name})")).replace(&format!("{{{p}}}"), &format!("{{{ASSETS}/{name}}}"));
            }
        }
    }
    (out, links)
}

/// The zip's name for a cropped image: the link `<id>-1.jpg?height=396&width=423&top_left_y=172&top_left_x=56`
/// is `images/<id>-1_396_423_172_56.jpg` there.
pub(super) fn cropped_name(url: &str) -> Option<String> {
    let (path, query) = url.split_once('?')?;
    let (stem, ext) = path.rsplit('/').next()?.rsplit_once('.')?;
    let q = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='));
    Some(format!("{stem}_{}_{}_{}_{}.{ext}", q("height")?, q("width")?, q("top_left_y")?, q("top_left_x")?))
}
