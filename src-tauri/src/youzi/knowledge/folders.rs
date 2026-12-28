//! 知识库 in search.db: what the folders hold, and building it (rules: knowledge.rs).

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub id: i64,
    pub source_id: i64,
    /// Relative to the folder; "" for a web page.
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    /// What its passages were made from.
    pub sha256: Option<String>,
    /// The space its passages were embedded in (embed.rs `Space`: model id, dimension, index::CHUNKS).
    pub model: Option<String>,
    pub dimension: Option<i64>,
    pub chunk_version: Option<i64>,
    /// Its passages match the size and mtime last seen.
    pub fresh: bool,
    /// The file as last seen couldn't be read.
    pub error: Option<String>,
}

pub(super) const DOC_COLS: &str = "id, source_id, path, size, mtime, sha256, model, dimension, chunk_version, fresh, error";

pub(super) fn doc_row(r: &rusqlite::Row) -> rusqlite::Result<Doc> {
    Ok(Doc { id: r.get(0)?, source_id: r.get(1)?, path: r.get(2)?, size: r.get(3)?, mtime: r.get(4)?, sha256: r.get(5)?, model: r.get(6)?, dimension: r.get(7)?, chunk_version: r.get(8)?, fresh: r.get(9)?, error: r.get(10)? })
}

impl Doc {
    /// Its passages were embedded in `space`.
    pub fn made_in(&self, space: &Space) -> bool {
        self.model.as_deref() == Some(space.model.as_str()) && self.dimension == Some(space.dimension) && self.chunk_version == Some(space.chunks)
    }
}

/// The current space's columns as ?1 (model), ?2 (dimension), ?3 (chunk_version).
pub(super) fn space_params(space: &Space) -> (String, i64, i64) {
    (space.model.clone(), space.dimension, space.chunks)
}

/// Needs (re)building in the space ?1…?3: changed since, or never made in it.
/// (New and changed images are taken off it into 本机识别's queue after each scan: scans.rs `adopt`.)
pub(super) const PENDING: &str = "(fresh = 0 OR (error IS NULL AND (model IS NULL OR model <> ?1 OR dimension IS NOT ?2 OR chunk_version IS NOT ?3)))";

pub fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

pub fn docs(search: &Connection, source: i64) -> Result<Vec<Doc>, String> {
    let mut st = search.prepare(&format!("SELECT {DOC_COLS} FROM kb_docs WHERE source_id = ?1 ORDER BY path")).map_err(err)?;
    let rows = st.query_map([source], doc_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn next_pending(search: &Connection, sources: &[i64], space: &Space) -> Result<Option<Doc>, String> {
    if sources.is_empty() {
        return Ok(None);
    }
    search
        .query_row(&format!("SELECT {DOC_COLS} FROM kb_docs WHERE source_id IN ({}) AND {PENDING} ORDER BY source_id, path LIMIT 1", id_list(sources)), space_params(space), doc_row)
        .optional()
        .map_err(err)
}

/// A readable file seen in a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
}

pub(super) fn skipped_dir(name: &str) -> bool {
    name == "node_modules" || name.rsplit_once('.').is_some_and(|(_, ext)| PACKAGES.contains(&ext.to_lowercase().as_str()))
}

/// The folder's readable files (subfolders too, by level), and whether there were more than MAX_FILES.
pub fn walk(folder: &Path) -> Result<(Vec<Seen>, bool), String> {
    if crate::youzi::assistants::janitor::rules::sealed(&folder.to_string_lossy()) || !std::fs::metadata(folder).is_ok_and(|m| m.is_dir()) {
        return Err("找不到这个文件夹".into());
    }
    let mut out = vec![];
    let mut queue: VecDeque<PathBuf> = VecDeque::from([PathBuf::new()]);
    while let Some(rel) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(folder.join(&rel)) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let Some(name) = e.file_name().to_str().map(String::from) else { continue };
            if name.starts_with('.') || name.starts_with("~$") || crate::youzi::assistants::janitor::rules::sealed_name(&name) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue }; // a symlink is neither a file nor a folder here
            let r = rel.join(&name);
            if ft.is_dir() {
                if !skipped_dir(&name) {
                    queue.push_back(r);
                }
                continue;
            }
            let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
            if !ft.is_file() || !(READABLE.contains(&ext.as_str()) || IMAGES.contains(&ext.as_str())) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() == 0 || meta.len() > files::MAX_BYTES {
                continue;
            }
            let mtime = mtime_of(&meta);
            out.push(Seen { path: r.to_string_lossy().to_string(), size: meta.len() as i64, mtime });
            if out.len() >= MAX_FILES {
                return Ok((out, true));
            }
        }
    }
    Ok((out, false))
}

/// Of the copies `added`, the PDFs and images 本机识别 may have to read: not built yet, or still waiting.
pub(super) fn unread(search: &Connection, sources: &[Source], added: &[i64]) -> Result<Vec<i64>, String> {
    let mut out = vec![];
    for id in added {
        if !sources.iter().any(|s| s.id == *id && !s.deleted && s.copy.as_deref().is_some_and(|f| scans::takes(f) && !is_svg(f))) {
            continue;
        }
        let doc = docs(search, *id)?.into_iter().next();
        if doc.is_none_or(|d| !d.fresh || matches!(d.error.as_deref(), Some(scans::WAITING | scans::IMAGE_WAITING))) {
            out.push(*id);
        }
    }
    Ok(out)
}

/// What a scan found in one source: new files are added, changed ones become pending, gone ones go.
/// Returns whether anything changed.
pub fn apply_scan(search: &Connection, source: i64, seen: &[Seen]) -> Result<bool, String> {
    let tx = Tx::begin(search)?;
    let have: HashMap<String, (i64, i64, i64)> = docs(&tx, source)?.into_iter().map(|d| (d.path, (d.id, d.size, d.mtime))).collect();
    let mut changed = false;
    for s in seen {
        match have.get(&s.path) {
            None => {
                tx.execute("INSERT INTO kb_docs (source_id, path, size, mtime) VALUES (?1, ?2, ?3, ?4)", params![source, s.path, s.size, s.mtime]).map_err(err)?;
                changed = true;
            }
            Some((id, size, mtime)) if (*size, *mtime) != (s.size, s.mtime) => {
                // (an image recognized before isn't any more: scans.rs `adopt`)
                tx.execute("UPDATE kb_docs SET size = ?1, mtime = ?2, fresh = 0, error = nullif(error, ?4) WHERE id = ?3", params![s.size, s.mtime, id, scans::IMAGE_WAITING]).map_err(err)?;
                changed = true;
            }
            Some(_) => {}
        }
    }
    let now: HashSet<&str> = seen.iter().map(|s| s.path.as_str()).collect();
    for (path, (id, _, _)) in &have {
        if !now.contains(path.as_str()) {
            tx.execute("DELETE FROM kb_docs WHERE id = ?1", [id]).map_err(err)?;
            changed = true;
        }
    }
    tx.commit()?;
    Ok(changed)
}

/// A web page is one doc; its size stands for its copy.
pub fn ensure_web(search: &Connection, source: i64, size: i64) -> Result<(), String> {
    apply_scan(search, source, &[Seen { path: String::new(), size, mtime: 0 }]).map(|_| ())
}

/// Drops what gone sources (and deleted web pages) left behind.
pub fn keep_sources(search: &Connection, keep: &HashSet<i64>) -> Result<(), String> {
    let have: Vec<i64> = {
        let mut st = search.prepare("SELECT DISTINCT source_id FROM kb_docs").map_err(err)?;
        let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    for s in have.into_iter().filter(|s| !keep.contains(s)) {
        search.execute("DELETE FROM kb_docs WHERE source_id = ?1", [s]).map_err(err)?;
    }
    Ok(())
}

/// 重新建立: every file is read and embedded again.
pub fn force(search: &Connection, source: i64) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    tx.execute("DELETE FROM kb_chunks WHERE doc_id IN (SELECT id FROM kb_docs WHERE source_id = ?1)", [source]).map_err(err)?;
    tx.execute("UPDATE kb_docs SET fresh = 0, sha256 = NULL, model = NULL, dimension = NULL, chunk_version = NULL, error = NULL WHERE source_id = ?1", [source]).map_err(err)?;
    tx.commit()
}

/// Tables were cut the old way before youzi v56 (rows numbered from the first data row): once per search.db (meta
/// `tables`), every table doc — a folder's table files, the table copies of `copies` sources — is built again like
/// 重新建立 (a copy cut again first, files.rs `renew`). Its old passages go now, so none is found meanwhile.
pub fn rebuild_old_tables(search: &Connection, copies: &[i64]) -> Result<(), String> {
    if crate::search::store::meta(search, "tables")?.as_deref() == Some("2") {
        return Ok(());
    }
    let docs = format!("(lower(path) GLOB '*.xlsx' OR lower(path) GLOB '*.xlsm' OR lower(path) GLOB '*.xls' OR lower(path) GLOB '*.ods' OR lower(path) GLOB '*.csv' OR source_id IN ({}))", id_list(copies));
    let tx = Tx::begin(search)?;
    tx.execute(&format!("DELETE FROM kb_chunks WHERE doc_id IN (SELECT id FROM kb_docs WHERE {docs})"), []).map_err(err)?;
    tx.execute(&format!("UPDATE kb_docs SET fresh = 0, sha256 = NULL, model = NULL, dimension = NULL, chunk_version = NULL, error = NULL WHERE {docs}"), []).map_err(err)?;
    crate::search::store::set_meta(&tx, "tables", "2")?;
    tx.commit()
}

/// PDFs and images attached before the Inbox had them recognized (2.2.0): once per search.db (meta `inbox_words`) they
/// are read again (one with its own words keeps its passages); the PDFs' pages are queued now, images by `adopt`.
pub fn reread_copies(search: &Connection, scans: &Scans, sources: &[Source]) -> Result<(), String> {
    if crate::search::store::meta(search, "inbox_words")?.is_some() {
        return Ok(());
    }
    let tx = Tx::begin(search)?;
    for s in sources.iter().filter(|s| !s.deleted && s.copy.as_deref().is_some_and(scans::takes)) {
        tx.execute("UPDATE kb_docs SET fresh = 0, error = NULL WHERE source_id = ?1", [s.id]).map_err(err)?;
        if scans::is_pdf(s.file("")) {
            scans.queue(s.id, "", None, false)?;
        }
    }
    crate::search::store::set_meta(&tx, "inbox_words", "1")?;
    tx.commit()
}

/// Subtitles in the Inbox indexed before 2.2.0 (without their times): once per search.db (meta `subtitles`) they are
/// built again, from the copy cut again (files.rs `renew`). Their old passages go now.
pub fn rebuild_old_subtitles(search: &Connection, sources: &[Source]) -> Result<(), String> {
    if crate::search::store::meta(search, "subtitles")?.is_some() {
        return Ok(());
    }
    let tx = Tx::begin(search)?;
    for s in sources.iter().filter(|s| s.copy.as_deref().is_some_and(|f| files::is_subtitles(&super::super::skills::files::ext_of(f)))) {
        force(&tx, s.id)?;
    }
    crate::search::store::set_meta(&tx, "subtitles", "1")?;
    tx.commit()
}

/// A passage made for a doc.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub segment: i64,
    pub label: String,
    pub content: String,
    /// int8 (vectors::to_blob).
    pub vector: Vec<u8>,
}

/// Passage vectors a doc has (in the space it was made in), by (label, text).
pub fn old_vectors(search: &Connection, doc: i64) -> Result<HashMap<(String, String), Vec<u8>>, String> {
    let mut st = search.prepare("SELECT label, content, vector FROM kb_chunks WHERE doc_id = ?1").map_err(err)?;
    let rows = st.query_map([doc], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The doc is still there (its row's id may be another file's by now: its source taken out while it was built).
fn there(search: &Connection, doc: &Doc) -> Result<bool, String> {
    search.query_row("SELECT EXISTS (SELECT 1 FROM kb_docs WHERE id = ?1 AND source_id = ?2 AND path = ?3)", params![doc.id, doc.source_id, doc.path], |r| r.get(0)).map_err(err)
}

/// Its new passages; current only if the file is still as it was when read (a scan may have seen it
/// change meanwhile).
pub fn save(search: &Connection, doc: &Doc, sha: &str, space: &Space, made: &[Made]) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    if !there(&tx, doc)? {
        return Ok(());
    }
    tx.execute("DELETE FROM kb_chunks WHERE doc_id = ?1", [doc.id]).map_err(err)?;
    {
        let mut st = tx.prepare("INSERT INTO kb_chunks (doc_id, ordinal, segment, label, content, vector) VALUES (?1, ?2, ?3, ?4, ?5, ?6)").map_err(err)?;
        for (i, m) in made.iter().enumerate() {
            st.execute(params![doc.id, i as i64, m.segment, m.label, m.content, m.vector]).map_err(err)?;
        }
    }
    tx.execute(
        "UPDATE kb_docs SET sha256 = ?1, model = ?2, dimension = ?3, chunk_version = ?4, error = NULL, fresh = (size = ?5 AND mtime = ?6) WHERE id = ?7",
        params![sha, space.model, space.dimension, space.chunks, doc.size, doc.mtime, doc.id],
    )
    .map_err(err)?;
    tx.commit()
}

/// The file couldn't be read: no passages until it changes.
pub fn fail(search: &Connection, doc: &Doc, error: &str) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    if !there(&tx, doc)? {
        return Ok(());
    }
    tx.execute("DELETE FROM kb_chunks WHERE doc_id = ?1", [doc.id]).map_err(err)?;
    tx.execute("UPDATE kb_docs SET sha256 = NULL, model = NULL, dimension = NULL, chunk_version = NULL, error = ?1, fresh = (size = ?2 AND mtime = ?3) WHERE id = ?4", params![error, doc.size, doc.mtime, doc.id]).map_err(err)?;
    tx.commit()
}

/// Touched but the same bytes: its passages stay.
pub fn unchanged(search: &Connection, doc: &Doc) -> Result<(), String> {
    search.execute("UPDATE kb_docs SET fresh = (size = ?1 AND mtime = ?2) WHERE id = ?3 AND source_id = ?4 AND path = ?5", params![doc.size, doc.mtime, doc.id, doc.source_id, doc.path]).map(|_| ()).map_err(err)
}

// ---------- building ----------

/// What a doc reads as: its name, sha256 and text.
pub type Read = (String, String, Vec<Segment>);

/// A stored copy whose text is what adding it extracted: a web page, any file 本机识别 doesn't read (or one gone from
/// `files`, youzi-files/).
pub(super) fn is_stored_text(files: &Path, src: &Source) -> bool {
    is_copy(&src.kind) && !(scans::takes(src.file("")) && src.on_disk(files, "").is_ok())
}

/// That text (`is_stored_text`).
pub(super) fn stored_text(youzi: &Connection, src: &Source) -> Result<Read, String> {
    let id = src.artifact_id.ok_or("副本不见了")?;
    files::usable(youzi, id)?;
    let sha: String = youzi.query_row("SELECT sha256 FROM artifacts WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
    Ok((src.name.clone(), sha, files::segments(youzi, id)?))
}

/// A folder's file (or a stored copy) as text, and how many of a PDF's pages still wait for 本机识别.
/// Err: it can't be read (kept as its error).
#[cfg(test)]
pub fn read_doc(youzi: &Connection, files: &Path, scans: &Scans, src: &Source, doc: &Doc) -> Result<(Read, usize), String> {
    if is_stored_text(files, src) {
        return Ok((stored_text(youzi, src)?, 0));
    }
    read_file(files, scans, src, &doc.path)
}

/// A folder's file, or a PDF or image in the Inbox, as the knowledge base reads it (slow: off the main thread): a PDF
/// with the pages 本机识别 has done so far (its `sha` is what the passages are made from, scans.rs), and how many still
/// wait; an image the same way, an SVG with words of its own as those.
pub fn read_file(files: &Path, scans: &Scans, src: &Source, rel: &str) -> Result<(Read, usize), String> {
    let (full, file) = (src.on_disk(files, rel)?, src.file(rel));
    if !scans::takes(file) {
        let p = files::read(&full, true)?;
        return Ok(((p.name, p.sha256, p.segments), 0));
    }
    let data = files::checked_bytes(&full)?;
    let name = if is_copy(&src.kind) { src.name.clone() } else { full.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() };
    if is_svg(file) {
        let words = super::super::office::svg_text(&files::decode(&data).unwrap_or_default());
        if !words.is_empty() {
            return Ok(((name, super::super::pdf::sha256_hex(&data), files::split_text(&words, false)), 0));
        }
    }
    let t = if is_image(file) { scans.read_image(&data)? } else { scans.read(&data)? };
    Ok(((name, t.made_from, t.segments), t.waiting))
}

/// Before embedding a library PDF or image: its waiting pages go into the queue (or it leaves it); the error to keep
/// when there is nothing to embed yet.
pub fn before_embed(scans: &Scans, src: &Source, doc: &Doc, read: &Read, waiting: usize) -> Result<Option<&'static str>, String> {
    let file = src.file(&doc.path);
    if !scans::takes(file) {
        return Ok(None);
    }
    let image = is_image(file);
    let sha = read.1.split('+').next().unwrap_or(&read.1);
    if waiting > 0 {
        scans.queue(src.id, &doc.path, Some(sha), image)?;
    } else {
        scans.unqueue(src.id, &doc.path)?;
    }
    Ok(read.2.is_empty().then_some(match (image, waiting > 0) {
        (false, true) => scans::WAITING,
        (false, false) => scans::NOTHING,
        (true, true) => scans::IMAGE_WAITING,
        (true, false) => scans::IMAGE_NOTHING,
    }))
}

/// After saving a PDF that was read while pages waited (`queued`: still is): if 本机识别 finished it
/// meanwhile, build it again.
pub fn after_save(search: &Connection, doc: &Doc, waiting: usize, queued: bool) -> Result<(), String> {
    if waiting > 0 && !queued {
        scans::build_again(search, doc.source_id, &doc.path)?;
    }
    Ok(())
}

/// A file of a folder source, refusing anything that would leave the folder.
pub fn file_path(src: &Source, rel: &str) -> Result<PathBuf, String> {
    let root = src.path.as_deref().ok_or("这不是文件夹")?;
    let r = Path::new(rel);
    if rel.is_empty() || r.is_absolute() || r.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("文件路径无效".into());
    }
    Ok(Path::new(root).join(r))
}

/// The passages of a doc's text, reusing `old` vectors (by label and text); Ok(Err) = the doc can't be
/// indexed (too long, a passage the service won't take); Err = the service failed.
pub async fn embed_doc(rt: &Runtime, model: &ServiceModel, name: &str, segs: &[Segment], old: &HashMap<(String, String), Vec<u8>>) -> Result<Result<Vec<Made>, String>, String> {
    let labels: HashMap<i64, String> = segs.iter().map(|s| (s.ordinal, s.label())).collect();
    let label = |p: &Piece| labels.get(&p.segment).cloned().unwrap_or_default();
    let mut list = index::pieces(segs);
    let too_long = || format!("太长了（超过 {} 段），没有建立索引", index::MAX_CHUNKS);
    if list.is_empty() {
        return Ok(Err("没有可以建立索引的文字".into()));
    }
    if list.len() > index::MAX_CHUNKS {
        return Ok(Err(too_long()));
    }
    let mut made: Vec<Made> = vec![];
    let mut start = 0;
    while start < list.len() {
        let reuse = |p: &Piece| old.get(&(label(p), p.content.clone())).cloned();
        if let Some(v) = reuse(&list[start]) {
            let p = &list[start];
            made.push(Made { segment: p.segment, label: label(p), content: p.content.clone(), vector: v });
            start += 1;
            continue;
        }
        let mut end = start;
        while end < list.len() && end - start < 16 && reuse(&list[end]).is_none() {
            end += 1;
        }
        let texts: Vec<String> = list[start..end].iter().map(|p| format!("{name} · {}\n{}", label(p), p.content)).collect();
        match embed::embed(rt, model, &texts, Input::Document).await {
            Ok(vs) => {
                for (p, v) in list[start..end].iter().zip(vs) {
                    made.push(Made { segment: p.segment, label: label(p), content: p.content.clone(), vector: vectors::to_blob(&vectors::quantize(&v)) });
                }
                start = end;
            }
            Err(EmbedError::TooLong) => {
                let halves: Vec<Piece> = list[start..end].iter().flat_map(|p| index::halve(&p.content).into_iter().map(move |c| Piece { segment: p.segment, content: c })).collect();
                if halves.len() <= end - start {
                    return Ok(Err("有一段文字没法建立索引".into()));
                }
                list.splice(start..end, halves);
                if list.len() > index::MAX_CHUNKS {
                    return Ok(Err(too_long()));
                }
            }
            Err(EmbedError::Failed(m)) => return Err(m),
        }
    }
    Ok(Ok(made))
}

/// Builds one pending doc. Err: the embedding service failed (the build stops).
pub(super) async fn build_doc(app: &AppHandle, model: &ServiceModel, doc: &Doc, src: &Source) -> Result<(), String> {
    let st = app.state::<AppState>();
    let scans = &st.youzi.scans;
    let files = st.youzi.files_dir().to_path_buf();
    let read = if is_stored_text(&files, src) {
        st.youzi.with_db(|c| Ok(stored_text(c, src).map(|r| (r, 0))))?
    } else {
        let (sc, s, d) = (scans.clone(), src.clone(), doc.clone());
        tauri::async_runtime::spawn_blocking(move || read_file(&files, &sc, &s, &d.path)).await.map_err(|e| e.to_string())?
    };
    let (read, waiting) = match read {
        Ok(r) => r,
        Err(e) => return st.search.with_db(|c| fail(c, doc, &e)),
    };
    let scan = before_embed(scans, src, doc, &read, waiting)?;
    if waiting > 0 {
        scans::wake(app);
    }
    let (name, sha, segs) = read;
    let space = Space::of(model, index::CHUNKS);
    let r = if let Some(e) = scan {
        st.search.with_db(|c| fail(c, doc, e))
    } else if doc.error.is_none() && doc.sha256.as_deref() == Some(sha.as_str()) && doc.made_in(&space) {
        st.search.with_db(|c| unchanged(c, doc))
    } else {
        let old = if doc.made_in(&space) { st.search.with_db(|c| old_vectors(c, doc.id))? } else { HashMap::new() };
        match embed_doc(&st.youzi.runtime, model, &name, &segs, &old).await? {
            Ok(made) => st.search.with_db(|c| save(c, doc, &sha, &space, &made)),
            Err(e) => st.search.with_db(|c| fail(c, doc, &e)),
        }
    };
    r?;
    let queued = waiting > 0 && scans.is_queued(doc.source_id, &doc.path)?;
    st.search.with_db(|c| after_save(c, doc, waiting, queued))
}

/// Builds the pending docs of `sources` until none is left. `start`: may start 8081; otherwise only
/// while it runs anyway. Err: the embedding service failed.
pub(super) async fn drain(app: &AppHandle, sources: &HashSet<i64>, start: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut model: Option<ServiceModel> = None;
    let mut ids: Vec<i64> = sources.iter().copied().collect();
    loop {
        let space = embed::space(&st.youzi, index::CHUNKS);
        if space.is_empty() {
            return Err("模型清单里没有向量模型".into());
        }
        let Some(doc) = st.search.with_db(|c| next_pending(c, &ids, &space))? else { return Ok(()) };
        // only its source, as it is now (thousands of images recognized come here one at a time)
        let Some(src) = st.youzi.with_db(|c| there_now(c, doc.source_id))? else {
            ids.retain(|id| *id != doc.source_id);
            continue;
        };
        let m = match &model {
            Some(m) if Space::of(m, index::CHUNKS) == space => m.clone(),
            _ if start => embed::prepare(app).await?,
            _ if st.youzi.runtime.service_status(Svc::Embedding).state == ServiceState::Running => st.youzi.runtime.service_model(Svc::Embedding).ok_or("模型清单里没有向量模型")?,
            _ => return Ok(()), // waits until a question needs it
        };
        model = Some(m.clone());
        st.youzi.kb.lock().current = Some(src.id);
        build_doc(app, &m, &doc, &src).await?;
    }
}
