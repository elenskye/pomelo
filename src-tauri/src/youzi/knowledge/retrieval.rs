//! 知识库 retrieval: passages like a question, and page images (rules: knowledge.rs).

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub source: i64,
    pub path: String,
    pub segment: i64,
    pub label: String,
    pub content: String,
    pub score: f32,
}

/// The `keep` passages of `sources` (made in `space`) most like `question`, scoring ≥ `min`.
#[cfg(test)]
pub fn similar(search: &Connection, sources: &[i64], space: &Space, question: &[f32], keep: usize, min: f32) -> Result<Vec<Hit>, String> {
    similar_under(search, sources, space, question, keep, min, "")
}

/// `similar` among the files whose path (relative to their folder) starts with `prefix` ("": all).
pub fn similar_under(search: &Connection, sources: &[i64], space: &Space, question: &[f32], keep: usize, min: f32, prefix: &str) -> Result<Vec<Hit>, String> {
    if sources.is_empty() || keep == 0 {
        return Ok(vec![]);
    }
    let q = vectors::quantize(question);
    let mut st = search
        .prepare(&format!("SELECT d.source_id, d.path, k.segment, k.label, k.content, k.vector FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.model = ?1 AND d.dimension = ?3 AND d.chunk_version = ?4 AND substr(d.path, 1, length(?2)) = ?2 AND d.source_id IN ({}) ORDER BY d.id, k.ordinal", id_list(sources)))
        .map_err(err)?;
    let mut rows = st.query(params![space.model, prefix, space.dimension, space.chunks]).map_err(err)?;
    let mut hits: Vec<Hit> = vec![];
    while let Some(r) = rows.next().map_err(err)? {
        let blob: Vec<u8> = r.get(5).map_err(err)?;
        let Some(v) = vectors::from_blob(&blob).filter(|v| v.values.len() == q.values.len()) else { continue };
        let score = vectors::dot(&q.values, &v.values) as f32 * q.scale * v.scale;
        if score < min {
            continue;
        }
        hits.push(Hit { source: r.get(0).map_err(err)?, path: r.get(1).map_err(err)?, segment: r.get(2).map_err(err)?, label: r.get(3).map_err(err)?, content: r.get(4).map_err(err)?, score });
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(keep);
    Ok(hits)
}

/// A hit as a passage of the question (labelled 「文件名 · 第 3 页」).
pub(super) fn passage(h: &Hit, scope: &Scope) -> Passage {
    let (src, library) = scope.sources.iter().find(|s| s.0.id == h.source).map_or((None, String::new()), |(s, l)| (Some(s), l.clone()));
    let name = if h.path.is_empty() { src.map_or_else(|| "网页".into(), |s| s.name.clone()) } else { folder_name(&h.path) };
    let label = if h.label.is_empty() { name } else { format!("{name} · {}", h.label) };
    Passage {
        artifact_id: src.and_then(|s| s.artifact_id).unwrap_or(0),
        segment_ordinal: h.segment,
        label,
        content: h.content.clone(),
        kb: Some(KbRef { source: h.source, path: h.path.clone(), library }),
    }
}

/// Passages for a question; an error means 8081 couldn't be used.
pub async fn retrieve(app: &AppHandle, question: &str, scope: &Scope) -> Result<Vec<Passage>, String> {
    retrieve_under(app, question, scope, "").await
}

/// `retrieve` among the files under `prefix` (a sub-folder like "seek-lenovo/"; Seeker's 公司资料).
pub async fn retrieve_under(app: &AppHandle, question: &str, scope: &Scope, prefix: &str) -> Result<Vec<Passage>, String> {
    if scope.sources.is_empty() {
        return Ok(vec![]);
    }
    prepare(app, scope).await?;
    let st = app.state::<AppState>();
    let model = embed::prepare(app).await?;
    let q = embed::embed(&st.youzi.runtime, &model, &[question.to_string()], Input::PassageQuery).await.map_err(String::from)?.pop().ok_or("向量服务没有返回问题的向量。")?;
    let ids: Vec<i64> = scope.ids().into_iter().collect();
    let space = Space::of(&model, index::CHUNKS);
    let pool: Vec<Passage> = st.search.with_db(|c| similar_under(c, &ids, &space, &q, index::POOL, index::POOL_MIN, prefix))?.iter().map(|h| passage(h, scope)).collect();
    // the rerank model picks from a wider pool (one request); without it, similarity alone
    match super::super::rerank::pick(app, question, &pool, |p| format!("{}\n{}", p.label, p.content), index::LIMIT).await {
        Some(picked) => Ok(picked),
        None => Ok(st.search.with_db(|c| similar_under(c, &ids, &space, &q, index::LIMIT, index::MIN_SCORE, prefix))?.iter().map(|h| passage(h, scope)).collect()),
    }
}

/// 查知识库 (pomelo_kb): passages for the model's own query, numbered as sources.
pub async fn search_tool(app: &AppHandle, scope: &Scope, sources: &mut super::super::cite::Sources, arguments: &str, budget: i64) -> super::super::data::Answer {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    let q = args["query"].as_str().unwrap_or("").trim().to_string();
    let answer = |label: String, state: &'static str, text: String| super::super::data::Answer { module: None, label, state, text, records: vec![] };
    if q.is_empty() {
        return answer("查知识库 · 没有要找的".into(), "failed", "没查：query 不能为空。".into());
    }
    let short: String = q.chars().take(20).collect();
    let found = match retrieve(app, &q, scope).await {
        Ok(p) => p,
        Err(e) => return answer(format!("查知识库「{short}」· 没查成"), "failed", format!("没查成：{e}")),
    };
    let mut lines = vec![if found.is_empty() { format!("知识库（{}）里没找到和「{q}」有关的。", scope.libraries.join("、")) } else { format!("知识库（{}）里和「{q}」有关的：", scope.libraries.join("、")) }];
    let mut used = super::super::context::estimate(&lines[0]);
    for p in &found {
        let n = sources.knowledge(p);
        let line = format!("【[{n}] {}】\n{}", p.label, p.content);
        let cost = super::super::context::estimate(&line);
        if used + cost > budget {
            break;
        }
        used += cost;
        lines.push(line);
    }
    answer(format!("查知识库「{short}」· {} 段", lines.len() - 1), "ok", lines.join("\n\n"))
}

/// 查知识库 (`pomelo_kb`) by its `view`: search (default), files, or one file read whole (outline /
/// read / find).
pub async fn kb_tool(app: &AppHandle, scope: &Scope, sources: &mut super::super::cite::Sources, arguments: &str, budget: i64, pdf: bool) -> super::super::data::Answer {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    match args["view"].as_str().unwrap_or("search") {
        "files" => app.state::<AppState>().search.with_db(|c| files_view(c, scope, &args, budget)).unwrap_or_else(|e| browse_failed("文件", &e)),
        "outline" | "read" | "find" => browse(app, scope, sources, &args, budget, pdf).await,
        "images" => images(app, scope, &args, pdf).await,
        "look" => browse_failed("看图", "现在的模型看不了图片"),
        _ => search_tool(app, scope, sources, arguments, budget).await,
    }
}

pub(super) fn browse_failed(what: &str, why: &str) -> super::super::data::Answer {
    super::super::data::Answer::failed(format!("知识库 · {what} · 没查成"), format!("没查成：{why}"))
}

/// A file of the scope as 查知识库 lists it: 「文件夹名/相对路径」, a web page by its title.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub source: Source,
    pub library: String,
    pub path: String,
    pub shown: String,
    pub size: i64,
    /// Last modified (local date).
    pub date: String,
    pub error: Option<String>,
}

/// Every file the scope's sources hold (as last scanned), in order.
pub fn listed(search: &Connection, scope: &Scope) -> Result<Vec<Listed>, String> {
    let mut out = vec![];
    // (two saved pages with one title, two folders with one name: each file its own name)
    let mut taken = HashSet::new();
    let mut st = search.prepare("SELECT path, size, date(mtime / 1000000000, 'unixepoch', 'localtime'), error FROM kb_docs WHERE source_id = ?1 ORDER BY path").map_err(err)?;
    for (src, library) in &scope.sources {
        let rows = st.query_map([src.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?))).map_err(err)?;
        for row in rows {
            let (path, size, date, error) = row.map_err(err)?;
            use crate::youzi::assistants::janitor::rules::sealed;
            // (a web page's name is its title)
            if sealed(&path) || match src.kind.as_str() { "folder" => sealed(src.path.as_deref().unwrap_or("")), "file" => sealed(&src.name), _ => false } {
                continue;
            }
            let shown = files::numbered(&if is_copy(&src.kind) { src.name.clone() } else { format!("{}/{path}", src.name) }, &mut taken);
            out.push(Listed { source: src.clone(), library: library.clone(), path, shown, size, date: date.unwrap_or_default(), error });
        }
    }
    Ok(out)
}

pub(super) fn size_text(b: i64) -> String {
    if b >= 1 << 20 { format!("{:.1} MB", b as f64 / 1048576.0) } else { format!("{} KB", (b + 1023) / 1024) }
}

/// `view=files`: what the libraries hold, those with every word of `keyword` in their path.
pub fn files_view(search: &Connection, scope: &Scope, args: &serde_json::Value, budget: i64) -> Result<super::super::data::Answer, String> {
    let words: Vec<String> = args["keyword"].as_str().unwrap_or("").split_whitespace().map(str::to_lowercase).collect();
    let all = listed(search, scope)?;
    let hits: Vec<&Listed> = all.iter().filter(|l| words.iter().all(|w| l.shown.to_lowercase().contains(w.as_str()))).collect();
    let libs = scope.libraries.join("、");
    let head = if words.is_empty() { format!("知识库（{libs}）里一共 {} 个文件（路径用在 view=outline / read / find 的 file 里）：", all.len()) } else { format!("知识库（{libs}）里路径含「{}」的文件 {} 个：", words.join(" "), hits.len()) };
    let mut lines = vec![head];
    let mut used = super::super::context::estimate(&lines[0]);
    for (i, l) in hits.iter().enumerate() {
        let file = l.source.file(&l.path);
        let kind = if l.source.kind == "web" {
            "网页".to_string()
        } else if is_image(file) {
            match l.error.as_deref() {
                Some(scans::IMAGE_WAITING) => "图片，还在本机识别，用 look 看".to_string(),
                Some(scans::IMAGE_NOTHING) => "图片，没认出字，用 look 看".to_string(),
                _ => "图片，字能读，样子用 look 看".to_string(),
            }
        } else if is_scan(l.error.as_deref()) {
            // (the pdf_* tools named only when the engine's list has them)
            let cat = super::super::skills::enginekit::known();
            let folder = l.source.kind == "folder"; // (they don't take a stored copy)
            match (l.error.as_deref() == Some(scans::WAITING), folder && cat.has("pdf_read"), folder && cat.has("pdf_render")) {
                (true, true, _) => "扫描件，还在本机识别，可以用 pdf_read 读".to_string(),
                (true, false, _) => "扫描件，还在本机识别".to_string(),
                (false, _, true) => "扫描件，没认出字，用 pdf_render 按页看".to_string(),
                (false, _, false) => "扫描件，没认出字，用 look 按页看".to_string(),
            }
        } else {
            Path::new(file).extension().map_or("文件".into(), |e| e.to_string_lossy().to_uppercase())
        };
        let broken = l.error.as_deref().filter(|e| !is_scan(Some(e)) && !scans::is_unread_image(Some(e))).map(|e| format!(" · 读不了：{e}")).unwrap_or_default();
        let line = format!("- {}（{kind} · {} · {}{broken}）", l.shown, size_text(l.size), l.date);
        if used + super::super::context::estimate(&line) > budget {
            lines.push(format!("……还有 {} 个没列出，可以用 keyword 缩小", hits.len() - i));
            break;
        }
        used += super::super::context::estimate(&line);
        lines.push(line);
    }
    let label = if words.is_empty() { format!("知识库 · 文件（{} 个）", all.len()) } else { format!("知识库 · 找文件「{}」· {} 个", words.join(" "), hits.len()) };
    Ok(super::super::data::Answer { module: None, label, state: "ok", text: lines.join("\n"), records: vec![] })
}

/// The listed file `file` names: its listed path, its path in the folder, or its file name (skills/mod.rs `pick_file`).
pub fn pick<'a>(all: &'a [Listed], file: &str) -> Result<&'a Listed, String> {
    use super::super::skills::{pick_file, Picked};
    let want = file.trim().trim_start_matches('/');
    if want.is_empty() {
        return Err("file 写文件的路径（view=files 列出的）".into());
    }
    match pick_file(all, want, |l, w| l.shown == w || l.path == w, |l| l.shown.as_str()) {
        Picked::One(l) => Ok(l),
        Picked::Many(many) => Err(format!("有 {} 个文件对得上，file 写完整的路径：{}", many.len(), many.iter().take(8).map(|l| l.shown.as_str()).collect::<Vec<_>>().join("、"))),
        _ => Err(format!("知识库里没有「{want}」（用 view=files 看有哪些）")),
    }
}

/// The file's text, fresh: from disk (whole tables; what 本机识别 has done so far), a stored copy's own text.
#[cfg(test)]
pub fn whole(youzi: &Connection, files: &Path, scans: &Scans, l: &Listed) -> Result<Read, String> {
    if is_stored_text(files, &l.source) {
        return stored_text(youzi, &l.source);
    }
    whole_file(files, scans, l)
}

/// `whole` of what is on disk (slow: off the main thread).
fn whole_file(files: &Path, scans: &Scans, l: &Listed) -> Result<Read, String> {
    let (read, waiting) = read_file(files, scans, &l.source, &l.path)?;
    match (read.2.is_empty(), is_image(l.source.file(&l.path)), waiting > 0) {
        (true, true, true) => Err(format!("{}：用 view=look 看", scans::IMAGE_WAITING)),
        (true, true, false) => Err(format!("{}：用 view=look 看", scans::IMAGE_NOTHING)),
        (true, false, true) => Err(scans::WAITING.into()),
        _ => Ok(read),
    }
}

/// `view=outline` / `read` / `find` over a file read whole; what is read is numbered as 知识库 passages
/// (its citation opens the file).
pub fn whole_view(l: &Listed, read: Read, sources: &mut super::super::cite::Sources, args: &serde_json::Value, budget: i64) -> super::super::data::Answer {
    let (name, _, segs) = read;
    if segs.is_empty() {
        return browse_failed(&format!("《{name}》"), "没有可以读的文字");
    }
    let budget = budget.min(super::super::data::MAX_RESULT * 2);
    let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
    let artifact = if is_copy(&l.source.kind) { l.source.artifact_id.unwrap_or(0) } else { 0 };
    let mut cite = |s: &Segment, label: &str, content: &str| sources.knowledge(&Passage { artifact_id: artifact, segment_ordinal: s.ordinal, label: label.into(), content: content.into(), kb: Some(kb.clone()) });
    use super::super::skills::files as views;
    match args["view"].as_str().unwrap_or("outline") {
        "read" => views::read_view("知识库", &name, &segs, args, budget, &mut cite),
        "find" => views::find_view("知识库", &[(name.as_str(), segs.as_slice())], args, budget, &mut |_, s, label, snippet| cite(s, label, snippet)),
        _ => {
            let mut text = views::outline(&name, &segs, 40);
            if super::super::context::estimate(&text) > budget {
                text = format!("{}\n……（目录太长，后面没给）", text.chars().take((budget * 2) as usize).collect::<String>());
            }
            super::super::data::Answer { module: None, label: format!("知识库 · 《{name}》的目录"), state: "ok", text, records: vec![] }
        }
    }
}

/// One file of the scope read whole (a folder's file is read off the main thread).
pub(super) async fn browse(app: &AppHandle, scope: &Scope, sources: &mut super::super::cite::Sources, args: &serde_json::Value, budget: i64, pdf: bool) -> super::super::data::Answer {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return browse_failed(&format!("「{}」", file.chars().take(30).collect::<String>()), &e),
    };

    // PDFs are the PDF 工具箱's while it can read them; else read here like the other files
    if let Some(hint) = super::super::skills::files::pdf_hint(pdf).filter(|_| l.source.kind == "folder" && scans::is_pdf(&l.path)) {
        return browse_failed(&format!("《{}》", l.shown), &format!("{hint}；file 写「{}」", l.shown));
    }
    let files = st.youzi.files_dir().to_path_buf();
    let read = if is_stored_text(&files, &l.source) {
        st.youzi.with_db(|c| Ok(stored_text(c, &l.source)))
    } else {
        let (one, sc) = (l.clone(), st.youzi.scans.clone());
        tauri::async_runtime::spawn_blocking(move || whole_file(&files, &sc, &one)).await.map_err(|e| e.to_string())
    };
    match read.and_then(|r| r) {
        Ok(r) => whole_view(&l, r, sources, args, budget),
        Err(e) => browse_failed(&format!("《{}》", l.shown), &e),
    }
}

/// `view=images`: what a Word, PowerPoint or PDF of the scope holds (read off the main thread).
pub(super) async fn images(app: &AppHandle, scope: &Scope, args: &serde_json::Value, pdf: bool) -> super::super::data::Answer {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return browse_failed(&format!("图片「{}」", file.chars().take(30).collect::<String>()), &e),
    };
    let ext = l.source.file(&l.path).rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
    if let Some(hint) = super::super::skills::files::pdf_hint(pdf).filter(|_| l.source.kind == "folder" && ext == "pdf") {
        return browse_failed(&format!("《{}》", l.shown), &format!("{hint}；file 写「{}」", l.shown));
    }
    if !super::super::office::holds_images(&ext) {
        return browse_failed(&format!("《{}》", l.shown), "能看图片的是 .docx、.pptx、.pdf");
    }
    let (one, files) = (l.clone(), st.youzi.files_dir().to_path_buf());
    let listed = tauri::async_runtime::spawn_blocking(move || {
        let data = std::fs::read(one.source.on_disk(&files, &one.path)?).map_err(|e| format!("读不了：{e}"))?;
        super::super::office::images_text(&one.shown, &data, &ext)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match listed {
        Ok(text) => super::super::data::Answer { module: None, label: format!("知识库 · 《{}》里的图片", l.shown), state: "ok", text, records: vec![] },
        Err(e) => browse_failed(&format!("《{}》", l.shown), &e),
    }
}

/// `view=look`: one image of the scope, shrunk for the model (sent after the tool results, chat.rs),
/// numbered as a 知识库 source (its citation opens the image); an image inside a Word, PowerPoint or PDF too
/// (its citation opens that file).
pub async fn look(app: &AppHandle, scope: &Scope, sources: &mut super::super::cite::Sources, args: &serde_json::Value) -> (super::super::data::Answer, Option<super::super::provider::Image>) {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return (browse_failed(&format!("看图「{}」", file.chars().take(30).collect::<String>()), &e), None),
    };
    let files = st.youzi.files_dir().to_path_buf();
    let doc_ext = l.source.file(&l.path).rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
    let artifact_id = l.source.artifact_id.unwrap_or(0);
    if l.source.kind == "folder" && doc_ext == "pdf" && super::super::skills::enginekit::known().has("pdf_render") {
        return (browse_failed(&format!("《{}》", l.shown), &format!("看 PDF 的某一页用 pdf_render（file 写「{}」，page 写第几页）", l.shown)), None);
    }
    if super::super::office::holds_images(&doc_ext) {
        let (one, wanted) = (l.clone(), args.clone());
        let tmp = std::env::temp_dir().join("pomelo-youzi-images");
        let shrunk = tauri::async_runtime::spawn_blocking(move || {
            let data = std::fs::read(one.source.on_disk(&files, &one.path)?).map_err(|e| format!("读不了：{e}"))?;
            super::super::office::look_at(&data, &doc_ext, &wanted, &tmp)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        return match shrunk {
            Ok((place, media_type, data)) => {
                let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
                let n = sources.knowledge(&Passage { artifact_id, segment_ordinal: 0, label: format!("{} · {place}", l.shown), content: format!("（看的是图片：{place}）"), kb: Some(kb) });
                let text = format!("[{n}] 《{}》{place}（知识库 · {}）附在下面那条消息里：看了再回答，用到时标 [{n}]。", l.shown, l.library);
                (super::super::data::Answer { module: None, label: format!("知识库 · 看《{}》{place}", l.shown), state: "ok", text, records: vec![] }, Some(super::super::provider::Image { media_type, data }))
            }
            Err(e) => (browse_failed(&format!("《{}》", l.shown), &e), None),
        };
    }
    if !is_image(l.source.file(&l.path)) {
        return (browse_failed(&format!("《{}》", l.shown), "这不是图片：文字用 outline / read 读"), None);
    }
    let (one, wanted) = (l.clone(), args.clone());
    let tmp = std::env::temp_dir().join("pomelo-youzi-images");
    let shrunk = tauri::async_runtime::spawn_blocking(move || picture(&one.source.on_disk(&files, &one.path)?, &wanted, &tmp))
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match shrunk {
        Ok((pages, media_type, data)) => {
            let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
            let place = pages.map(|(page, _)| format!("第 {page} 页")).unwrap_or_default();
            let n = sources.knowledge(&Passage { artifact_id, segment_ordinal: 0, label: format!("{} · {}", l.shown, if place.is_empty() { "图片" } else { &place }), content: String::new(), kb: Some(kb) });
            let more = pages.map(|(_, count)| format!("共 {count} 页，看别的页用 page 写第几页。")).unwrap_or_default();
            let text = format!("[{n}] 图片《{}》{place}（知识库 · {}）附在下面那条消息里：看了再回答，用到时标 [{n}]。{more}", l.shown, l.library);
            (super::super::data::Answer { module: None, label: format!("知识库 · 看图《{}》{place}", l.shown), state: "ok", text, records: vec![] }, Some(super::super::provider::Image { media_type, data }))
        }
        Err(e) => (browse_failed(&format!("《{}》", l.shown), &e), None),
    }
}

/// An image as sent: (its page and how many, a TIFF of several), media type, base64.
pub(super) fn picture(path: &Path, args: &serde_json::Value, tmp: &Path) -> Result<(Option<(usize, usize)>, String, String), String> {
    use super::super::{office, pdf};
    let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let media = office::image_type(&ext).ok_or("不认识这种图片")?;
    if !path.is_file() {
        return Err("找不到这张图片，可能已经移走或删除了".into());
    }
    if media == "image/tiff" {
        let pages = pdf::images_to_pdf(&[path.to_path_buf()])?;
        let count = pdf::page_count(&pages)?;
        if count > 1 {
            let page = args["page"].as_u64().or_else(|| args["page"].as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(1) as usize;
            let (_, media_type, data) = office::look_at(&pages, "pdf", &serde_json::json!({ "page": page }), tmp)?;
            return Ok((Some((page, count)), media_type, data));
        }
    }
    office::image_for_model(path, media, tmp).map(|(media_type, data)| (None, media_type, data))
}

/// What the composer's menu says about the scope.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KbPlan {
    pub libraries: Vec<String>,
    /// Files with passages (for the current embedding model) and files still to (re)build.
    pub ready: i64,
    pub pending: i64,
    /// Sources not sent to a cloud model.
    pub skipped: Vec<String>,
}

pub fn plan(search: &Connection, scope: &Scope, space: &Space) -> Result<KbPlan, String> {
    let ids: Vec<i64> = scope.ids().into_iter().collect();
    let (ready, pending) = if ids.is_empty() {
        (0, 0)
    } else {
        search
            .query_row(
                &format!("SELECT coalesce(sum(model = ?1 AND dimension = ?2 AND chunk_version = ?3 AND error IS NULL), 0), coalesce(sum({PENDING}), 0) FROM kb_docs WHERE source_id IN ({})", id_list(&ids)),
                space_params(space),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?
    };
    Ok(KbPlan { libraries: scope.libraries.clone(), ready, pending, skipped: scope.skipped.clone() })
}

// ---------- page images (1.2.0) ----------

/// Page images that go with one question's (or one search's) 知识库 passages, at most.
pub const MAX_PAGE_IMAGES: usize = 6;
/// A page image's longer side (what a cloud model is sent).
pub(super) const PAGE_SIDE: u32 = 1568;

/// A file's modification time as `walk` sees it (ns).
pub(super) fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64)
}

/// The PDF page a 知识库 passage is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub file: PathBuf,
    pub page: u32,
}

/// Which of `passages` (source, file, label) come with their page, and the pages (one per page, the first
/// `max`). Not for a web page, a source not sent to the cloud, a file gone or changed since it was indexed
/// (`seen`: the size and mtime its passages were made from), or a passage over several pages.
pub fn plan_shots(passages: &[(i64, String, String)], sources: &HashMap<i64, Source>, seen: &HashMap<(i64, String), (i64, i64)>, max: usize) -> (Vec<Option<usize>>, Vec<Shot>) {
    let mut shots: Vec<Shot> = vec![];
    let mut place = |(source, path, label): &(i64, String, String)| -> Option<usize> {
        let src = sources.get(source).filter(|s| s.kind == "folder" && s.cloud && !s.deleted)?;
        let page = u32::try_from(files::page_of(label).filter(|_| scans::is_pdf(path))?).ok()?;
        let &(size, mtime) = seen.get(&(*source, path.clone()))?;
        let file = file_path(src, path).ok()?;
        let meta = std::fs::metadata(&file).ok()?;
        if meta.len() as i64 != size || mtime_of(&meta) != mtime {
            return None;
        }
        let shot = Shot { file, page };
        match shots.iter().position(|s| *s == shot) {
            Some(i) => Some(i),
            None if shots.len() < max => {
                shots.push(shot);
                Some(shots.len() - 1)
            }
            None => None,
        }
    };
    let marks = passages.iter().map(&mut place).collect();
    (marks, shots)
}

/// The pages drawn as a cloud model gets them (each file read once); None where one can't be drawn.
pub fn render_shots(shots: &[Shot]) -> Vec<Option<super::super::provider::Image>> {
    let mut docs: HashMap<PathBuf, Option<engine_pdf::Document>> = HashMap::new();
    shots
        .iter()
        .map(|s| {
            let doc = docs.entry(s.file.clone()).or_insert_with(|| std::fs::read(&s.file).ok().and_then(|d| super::super::pdf::open(&d).ok()));
            let jpeg = doc.as_ref()?.render(s.page, engine_pdf::ImageFormat::Jpeg, PAGE_SIDE).ok()?;
            Some(super::super::provider::Image { media_type: "image/jpeg".into(), data: super::super::office::base64(&jpeg.bytes) })
        })
        .collect()
}

/// The page images of `passages` for a cloud model (at most `max`), and which image each passage has.
pub async fn page_images(app: &AppHandle, passages: Vec<(i64, String, String)>, max: usize) -> (Vec<Option<usize>>, Vec<super::super::provider::Image>) {
    let none = |n: usize| (vec![None; n], vec![]);
    if passages.is_empty() || max == 0 {
        return none(passages.len());
    }
    let st = app.state::<AppState>();
    let ids: HashSet<i64> = passages.iter().map(|p| p.0).collect();
    let Ok(srcs) = st.youzi.with_db(|c| sources(c, None)) else { return none(passages.len()) };
    let srcs: HashMap<i64, Source> = srcs.into_iter().filter(|s| ids.contains(&s.id)).map(|s| (s.id, s)).collect();
    let id_text = id_list(&ids.into_iter().collect::<Vec<_>>());
    let seen = st.search.with_db(|c| {
        let mut q = c.prepare(&format!("SELECT source_id, path, size, mtime FROM kb_docs WHERE fresh = 1 AND source_id IN ({id_text})")).map_err(err)?;
        let rows = q.query_map([], |r| Ok(((r.get::<_, i64>(0)?, r.get::<_, String>(1)?), (r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))).map_err(err)?;
        rows.collect::<Result<HashMap<_, _>, _>>().map_err(err)
    });
    let Ok(seen) = seen else { return none(passages.len()) };
    let n = passages.len();
    tauri::async_runtime::spawn_blocking(move || {
        let (marks, shots) = plan_shots(&passages, &srcs, &seen, max);
        let drawn = render_shots(&shots);
        // drop the pages that couldn't be drawn, renumbering the rest
        let mut kept = vec![];
        let mut new_index = vec![None; drawn.len()];
        for (i, d) in drawn.into_iter().enumerate() {
            if let Some(image) = d {
                new_index[i] = Some(kept.len());
                kept.push(image);
            }
        }
        (marks.into_iter().map(|m| m.and_then(|i| new_index[i])).collect(), kept)
    })
    .await
    .unwrap_or_else(|_| none(n))
}
