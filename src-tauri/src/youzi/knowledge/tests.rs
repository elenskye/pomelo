use super::*;
use crate::youzi::files::tests::add;
use crate::youzi::runtime::LlmPaths;
use crate::youzi::store::tests::memory_db;
use crate::youzi::Mode;

fn mock_rt() -> (Runtime, ServiceModel) {
    let rt = Runtime::new(Mode::Mock, LlmPaths::new(Path::new("/nonexistent-home")));
    let m = rt.service_model(Svc::Embedding).unwrap();
    (rt, m)
}

/// The mock embedding model's space for the 知识库.
fn mock_space() -> Space {
    Space::of(&mock_rt().1, index::CHUNKS)
}

/// Builds every pending doc of `source` the way `drain` does; (passages embedded, passages whose
/// vector was kept).
pub async fn build_source(youzi: &Connection, search: &Connection, source: i64, rt: &Runtime, model: &ServiceModel) -> (usize, usize) {
    build_with(youzi, search, &scans::tests::memory(), Path::new("/nonexistent"), source, rt, model).await
}

/// `files`: where the stored copies are.
pub async fn build_with(youzi: &Connection, search: &Connection, scans: &Scans, files: &Path, source: i64, rt: &Runtime, model: &ServiceModel) -> (usize, usize) {
    let src = super::source(youzi, source).unwrap();
    let space = Space::of(model, index::CHUNKS);
    let (mut embedded, mut kept) = (0, 0);
    while let Some(doc) = next_pending(search, &[source], &space).unwrap() {
        match read_doc(youzi, files, scans, &src, &doc) {
            Err(e) => fail(search, &doc, &e).unwrap(),
            Ok((read, waiting)) => {
                let scan = before_embed(scans, &src, &doc, &read, waiting).unwrap();
                let (name, sha, segs) = read;
                if let Some(e) = scan {
                    fail(search, &doc, e).unwrap();
                } else if doc.error.is_none() && doc.sha256.as_deref() == Some(sha.as_str()) && doc.made_in(&space) {
                    unchanged(search, &doc).unwrap();
                } else {
                    let old = if doc.made_in(&space) { old_vectors(search, doc.id).unwrap() } else { HashMap::new() };
                    match embed_doc(rt, model, &name, &segs, &old).await.unwrap() {
                        Ok(made) => {
                            let reused = made.iter().filter(|m| old.contains_key(&(m.label.clone(), m.content.clone()))).count();
                            (embedded, kept) = (embedded + made.len() - reused, kept + reused);
                            save(search, &doc, &sha, &space, &made).unwrap()
                        }
                        Err(e) => fail(search, &doc, &e).unwrap(),
                    }
                }
                let queued = waiting > 0 && scans.is_queued(doc.source_id, &doc.path).unwrap();
                after_save(search, &doc, waiting, queued).unwrap();
            }
        }
    }
    (embedded, kept)
}

/// With the mock model.
pub fn build_all(youzi: &Connection, search: &Connection, source: i64) {
    let (rt, model) = mock_rt();
    tauri::async_runtime::block_on(build_source(youzi, search, source, &rt, &model));
}

fn scan_one(youzi: &Connection, search: &Connection, source: i64) -> bool {
    let s = super::source(youzi, source).unwrap();
    let (seen, _) = walk(Path::new(s.path.as_deref().unwrap())).unwrap();
    apply_scan(search, source, &seen).unwrap()
}

#[test]
fn libraries_sources_and_choices() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("kb-sources");
    let (a, b) = (dir.join("工作"), dir.join("工作/子文件夹"));
    std::fs::create_dir_all(&b).unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    assert!(create_library(&c, " ").is_err());
    let work = create_library(&c, "工作").unwrap();
    assert!(create_library(&c, "工作").unwrap_err().contains("已经有"));
    let life = create_library(&c, "生活").unwrap();
    assert_eq!(libraries(&c).unwrap().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Inbox", "工作", "生活"]);
    reorder_libraries(&c, &[life, work]).unwrap();
    assert_eq!(libraries(&c).unwrap()[1].id, life); // the Inbox stays first
    assert!(reorder_libraries(&c, &[life]).is_err());
    rename_library(&c, life, "日常").unwrap();

    let f = add_folder(&c, work, &a, &data).unwrap();
    assert!(add_folder(&c, work, &a, &data).unwrap_err().contains("已经有"));
    assert!(add_folder(&c, work, &b, &data).unwrap_err().contains("重叠"));
    assert!(add_folder(&c, life, &b, &data).is_ok()); // another library may
    assert!(add_folder(&c, work, &data, &data).unwrap_err().contains("Pomelo 自己的数据"));
    assert!(add_folder(&c, work, &dir.join("没有"), &data).is_err());
    let s = source(&c, f).unwrap();
    assert_eq!((s.kind.as_str(), s.name.as_str(), s.cloud), ("folder", "工作", true));
    set_cloud(&c, f, false).unwrap();
    // a web page: only a saved page
    let note = add(&c, &dir, "笔记.md", b"# x\ny");
    assert!(add_web(&c, work, note).unwrap_err().contains("只能添加网页"));
    let page = files::store(&c, &dir.join("files"), &files::prepare_web("https://example.com/a", "租房指南", "# 租房\n押一付三")).unwrap();
    let w = add_web(&c, work, page).unwrap();
    assert!(add_web(&c, work, page).is_err());
    assert_eq!(source(&c, w).unwrap().name, "租房指南");

    // what a question searches: own > all; cloud leaves out what isn't allowed
    let sess = crate::youzi::chat::begin_run(&c, None, "问题", "local:x", "X").unwrap().session_id;
    c.execute("UPDATE sessions SET kind = 'temp' WHERE id = ?1", [sess]).unwrap(); // a 子对话 has only what it chose
    assert_eq!(scope(&c, Some(sess), None, false).unwrap(), None); // switch off
    set_knowledge(&c, sess, true).unwrap();
    let all = scope(&c, Some(sess), None, false).unwrap().unwrap();
    assert_eq!(all.libraries, ["Inbox", "日常", "工作"]); // all of them, the Inbox too
    set_chosen(&c, sess, &[work]).unwrap();
    let own = scope(&c, Some(sess), None, true).unwrap().unwrap();
    assert_eq!((own.libraries.clone(), own.sources.len(), own.skipped.clone()), (vec!["工作".to_string()], 1, vec!["工作".to_string()]));
    set_chosen(&c, sess, &[life]).unwrap();
    assert_eq!(scope(&c, Some(sess), None, false).unwrap().unwrap().libraries, ["日常"]);
    let d = Draft { on: true, libraries: vec![work] };
    assert_eq!(scope(&c, None, Some(&d), false).unwrap().unwrap().libraries, ["工作"]);
    // deleting a library takes its sources and choices
    delete_library(&c, life).unwrap();
    assert!(chosen(&c, sess).unwrap().is_empty());
    assert_eq!(scope(&c, Some(sess), None, false).unwrap().unwrap().libraries, ["Inbox", "工作"]); // all again
    remove_source(&c, w).unwrap();
    assert_eq!(sources(&c, None).unwrap().len(), 1);
}

#[test]
fn scans_find_new_changed_and_gone_files() {
    let dir = crate::db::tests::temp_dir("kb-walk");
    let root = dir.join("库");
    std::fs::create_dir_all(root.join("子/更深")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("x.app")).unwrap();
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    for (p, t) in [("a.md", "A"), ("子/b.txt", "B"), ("子/更深/c.csv", "x,y\n1,2"), (".隐藏.md", "h"), ("~$临时.docx", "t"), ("VAULT.png", "v"), ("图.png", "i"), ("空.txt", ""), (".git/d.md", "g"), ("x.app/e.md", "e"), ("node_modules/f.md", "f")] {
        std::fs::write(root.join(p), t).unwrap();
    }
    std::os::unix::fs::symlink(root.join("a.md"), root.join("链接.md")).unwrap();
    let (seen, cut) = walk(&root).unwrap();
    assert_eq!(seen.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(), ["a.md", "图.png", "子/b.txt", "子/更深/c.csv"]);
    assert!(!cut);
    assert!(walk(&dir.join("没有")).is_err());

    let s = crate::search::store::tests::memory_db();
    assert!(apply_scan(&s, 1, &seen).unwrap());
    assert!(!apply_scan(&s, 1, &seen).unwrap());
    assert_eq!(next_pending(&s, &[1], &mock_space()).unwrap().unwrap().path, "a.md");
    // an image waits to be recognized, nothing to build till then
    assert!(is_image("图.png") && is_image("x/Y.JPG") && !is_image("a.md"));
    apply_scan(&s, 2, &seen[1..2]).unwrap();
    assert_eq!(scans::adopt(&s, &scans::tests::memory(), &[]).unwrap(), 2);
    assert!(next_pending(&s, &[2], &mock_space()).unwrap().is_none());
    let src2 = Source { id: 2, library_id: 1, kind: "folder".into(), name: "图库".into(), path: Some(root.display().to_string()), url: None, artifact_id: None, deleted: false, cloud: true, copy: None };
    let v = source_view(&s, src2, &mock_space()).unwrap();
    assert_eq!((v.files, v.images, v.pending), (0, 1, 0));
    let mut later = seen.clone();
    later[0].mtime += 1;
    later.remove(2);
    assert!(apply_scan(&s, 1, &later).unwrap());
    assert_eq!(docs(&s, 1).unwrap().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["a.md", "图.png", "子/更深/c.csv"]);
    keep_sources(&s, &HashSet::new()).unwrap();
    assert!(docs(&s, 1).unwrap().is_empty());
    // paths never leave the folder
    let src = Source { id: 1, library_id: 1, kind: "folder".into(), name: "库".into(), path: Some(root.display().to_string()), url: None, artifact_id: None, deleted: false, cloud: true, copy: None };
    assert!(file_path(&src, "../x.md").is_err() && file_path(&src, "/etc/hosts").is_err() && file_path(&src, "").is_err());
    assert_eq!(file_path(&src, "子/b.txt").unwrap(), root.join("子/b.txt"));
}

/// A VAULT file is never listed, a copy in the Inbox neither; a web page titled so is only a page.
#[test]
fn a_vault_copy_is_not_listed() {
    let s = crate::search::store::tests::memory_db();
    let of = |id: i64, kind: &str, name: &str| Source { id, library_id: 1, kind: kind.into(), name: name.into(), path: None, url: None, artifact_id: Some(id), deleted: false, cloud: true, copy: None };
    for id in 1..=3 {
        s.execute("INSERT INTO kb_docs (source_id, path, size, mtime) VALUES (?1, '', 1, 1)", [id]).unwrap();
    }
    let scope = Scope { sources: vec![(of(1, "file", "VAULT.png"), "库".into()), (of(2, "file", "图.png"), "库".into()), (of(3, "web", "Vault"), "库".into())], ..Default::default() };
    assert_eq!(listed(&s, &scope).unwrap().iter().map(|l| l.shown.as_str()).collect::<Vec<_>>(), ["图.png", "Vault"]);
}

/// 查知识库 lists what the libraries hold and reads one file whole, citing what it read.
#[test]
fn browsing_and_reading_a_whole_file() {
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let dir = crate::db::tests::temp_dir("kb-browse");
    let root = dir.join("租房");
    std::fs::create_dir_all(root.join("合同")).unwrap();
    let body: String = (1..=5).map(|i| format!("# 第{i}条\n{}\n\n", if i == 4 { "押金在退房后七天内退还。" } else { "其他约定。" })).collect();
    std::fs::write(root.join("合同/租房合同.md"), body).unwrap();
    std::fs::write(root.join("清单.txt"), "钥匙两把").unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let lib = create_library(&c, "生活").unwrap();
    let src = add_folder(&c, lib, &root, &data).unwrap();
    scan_one(&c, &s, src);
    let scope = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, src).unwrap(), "生活".into())], skipped: vec![] };
    // the files
    let a = files_view(&s, &scope, &serde_json::json!({ "view": "files" }), 4000).unwrap();
    assert!(a.text.contains("一共 2 个文件") && a.text.contains("- 租房/合同/租房合同.md（MD · 1 KB") && a.text.contains("- 租房/清单.txt（TXT"), "{}", a.text);
    let a = files_view(&s, &scope, &serde_json::json!({ "view": "files", "keyword": "合同" }), 4000).unwrap();
    assert!(a.label.contains("找文件「合同」· 1 个") && !a.text.contains("清单"), "{}", a.text);
    // a file by its path or its name
    let all = listed(&s, &scope).unwrap();
    assert_eq!(pick(&all, "租房合同.md").unwrap().path, "合同/租房合同.md");
    assert!(pick(&all, "没有.md").unwrap_err().contains("view=files"));
    let l = pick(&all, "租房/合同/租房合同.md").unwrap();
    // two folders with one name: each file its own, none guessed
    let twice = Scope { sources: vec![scope.sources[0].clone(), scope.sources[0].clone()], ..scope.clone() };
    let both = listed(&s, &twice).unwrap();
    assert_eq!(both.iter().map(|l| l.shown.as_str()).collect::<Vec<_>>(), ["租房/合同/租房合同.md", "租房/清单.txt", "租房/合同/租房合同 (2).md", "租房/清单 (2).txt"]);
    assert_eq!(pick(&both, "租房/清单 (2).txt").unwrap().shown, "租房/清单 (2).txt");
    // outline, read (cited as 知识库 passages: the citation opens the file), find
    let mut sources = crate::youzi::cite::Sources::default();
    let o = whole_view(l, whole(&c, Path::new(""), &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "outline" }), 4000);
    assert!(o.text.contains("第 4 段 · 第4条：押金在退房后七天内退还"), "{}", o.text);
    let r = whole_view(l, whole(&c, Path::new(""), &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "read", "from": 4 }), 4000);
    assert!(r.text.starts_with("【[1] 租房合同.md · 第4条】") && r.label == "知识库 · 读《租房合同.md》第 4 段", "{r:?}");
    assert_eq!((sources.0[0].kb_source, sources.0[0].kb_path.as_deref()), (Some(src), Some("合同/租房合同.md")));
    let f = whole_view(l, whole(&c, Path::new(""), &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "find", "keyword": "押金" }), 4000);
    assert!(f.text.contains("找到 1 段") && f.label.contains("在《租房合同.md》里找「押金」"), "{f:?}");
}

#[test]
fn passages_of_a_pdf_bring_their_page_unless_not_for_the_cloud_gone_or_changed() {
    let dir = crate::db::tests::temp_dir("kb-shots");
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    let pdf = crate::youzi::pdf::tests::sample_pdf(&["Page one words", "Page two words", "Page three words"]);
    std::fs::write(root.join("a.pdf"), &pdf).unwrap();
    std::fs::write(root.join("b.pdf"), &pdf).unwrap();
    let folder = |id: i64, cloud: bool| Source { id, library_id: 1, kind: "folder".into(), name: "资料".into(), path: Some(root.to_string_lossy().into()), url: None, artifact_id: None, deleted: false, cloud, copy: None };
    let sources = HashMap::from([(1, folder(1, true)), (2, folder(2, false)), (3, Source { kind: "web".into(), path: None, ..folder(3, true) })]);
    let now = |name: &str| {
        let m = std::fs::metadata(root.join(name)).unwrap();
        (m.len() as i64, mtime_of(&m))
    };
    let seen = HashMap::from([((1, "a.pdf".to_string()), now("a.pdf")), ((1, "b.pdf".to_string()), (now("b.pdf").0 + 1, now("b.pdf").1)), ((2, "a.pdf".to_string()), now("a.pdf")), ((1, "gone.pdf".to_string()), (1, 1))]);
    let p = |source: i64, path: &str, label: &str| (source, path.to_string(), label.to_string());
    let passages = [
        p(1, "a.pdf", "a.pdf · 第 2 页"),
        p(1, "a.pdf", "a.pdf · 第 2 页 · 本机识别"), // the same page: the same image
        p(1, "a.pdf", "a.pdf · 第 3 页"),
        p(2, "a.pdf", "a.pdf · 第 1 页"),    // not sent to the cloud
        p(1, "b.pdf", "b.pdf · 第 1 页"),    // changed since indexed
        p(1, "gone.pdf", "gone.pdf · 第 1 页"), // gone
        p(3, "", "网页 · 第 1 页"),           // a web page
        p(1, "a.pdf", "a.pdf · 第 1–2 页"),   // over two pages
        p(1, "notes.md", "notes.md · 第 1 页"),
    ];
    let (marks, shots) = plan_shots(&passages, &sources, &seen, 6);
    assert_eq!(marks, [Some(0), Some(0), Some(1), None, None, None, None, None, None]);
    assert_eq!(shots.iter().map(|s| (s.file.file_name().unwrap().to_string_lossy().to_string(), s.page)).collect::<Vec<_>>(), [("a.pdf".into(), 2), ("a.pdf".into(), 3)]);
    // at most `max` pages
    let (marks, shots) = plan_shots(&passages, &sources, &seen, 1);
    assert_eq!((&marks[..3], shots.len()), (&[Some(0), Some(0), None][..], 1));
    // drawn as sent: the page asked for
    let drawn = render_shots(&plan_shots(&passages, &sources, &seen, 6).1);
    let want = crate::youzi::office::base64(&crate::youzi::pdf::page_jpeg(&pdf, 3, PAGE_SIDE).unwrap());
    assert_eq!(drawn[1].as_ref().map(|i| (i.media_type.as_str(), i.data == want)), Some(("image/jpeg", true)));
    assert!(render_shots(&[Shot { file: root.join("a.pdf"), page: 9 }])[0].is_none());
}

#[test]
fn scans_are_recognized_in_the_background_then_built_again() {
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let sc = scans::tests::memory();
    let dir = crate::db::tests::temp_dir("kb-scans");
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    let words = "A page of text long enough to stand for the whole page.";
    std::fs::write(root.join("扫描.pdf"), scans::tests::scanned_pdf(&["", ""])).unwrap();
    std::fs::write(root.join("论文.pdf"), scans::tests::scanned_pdf(&[words, words, words, ""])).unwrap();
    std::fs::write(root.join("旧扫描.pdf"), scans::tests::scanned_pdf(&[""])).unwrap();
    let lib = create_library(&c, "生活").unwrap();
    let f = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
    scan_one(&c, &s, f);
    let (rt, model) = mock_rt();
    let build = || tauri::async_runtime::block_on(build_with(&c, &s, &sc, Path::new(""), f, &rt, &model));
    let labels = |path: &str| -> Vec<String> {
        let mut st = s.prepare("SELECT k.label FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.path = ?1 ORDER BY k.ordinal").unwrap();
        st.query_map([path], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    build();
    // the scan waits (a scan by name, no passages); the paper has its text pages; both queued
    let list = docs(&s, f).unwrap();
    let doc = |p: &str| list.iter().find(|d| d.path == p).unwrap().clone();
    assert_eq!(doc("扫描.pdf").error.as_deref(), Some(scans::WAITING));
    assert!(doc("论文.pdf").error.is_none());
    assert_eq!(labels("论文.pdf"), ["第 1 页", "第 2 页", "第 3 页"]);
    assert!(sc.is_queued(f, "扫描.pdf").unwrap() && sc.is_queued(f, "论文.pdf").unwrap());
    // one seen before 1.2 (listed by name) joins the queue
    s.execute("UPDATE kb_docs SET error = ?1 WHERE path = '旧扫描.pdf'", [files::SCANNED_PDF]).unwrap();
    sc.unqueue(f, "旧扫描.pdf").unwrap();
    assert_eq!(scans::adopt(&s, &sc, &[]).unwrap(), 1);
    assert!(sc.is_queued(f, "旧扫描.pdf").unwrap());
    let v = source_view(&s, source(&c, f).unwrap(), &Space::of(&model, index::CHUNKS)).unwrap();
    assert_eq!((v.files, v.scans, v.ready), (1, 2, 1));
    // the worker, a file at a time (the old scan reads nothing), each built again
    let fake = |_: &engine_pdf::Document, page: u32, _: &engine_pdf::Cancel| Ok::<_, String>(format!("Recognized words of page {page}"));
    let nothing = |_: &engine_pdf::Document, _: u32, _: &engine_pdf::Cancel| Ok::<_, String>(String::new());
    while let Some(next) = sc.with_db(|q| q.query_row("SELECT path FROM queue ORDER BY seq LIMIT 1", [], |r| r.get::<_, String>(0)).optional().map_err(err)).unwrap() {
        let ocr: &dyn Fn(&engine_pdf::Document, u32, &engine_pdf::Cancel) -> Result<String, String> = if next == "旧扫描.pdf" { &nothing } else { &fake };
        let (from, path) = scans::tests::run_one(&sc, &[source(&c, f).unwrap()], Path::new(""), ocr).unwrap();
        scans::build_again(&s, from, &path).unwrap();
    }
    build();
    assert_eq!(labels("扫描.pdf"), ["第 1 页 · 本机识别", "第 2 页 · 本机识别"]);
    assert_eq!(labels("论文.pdf"), ["第 1 页", "第 2 页", "第 3 页", "第 4 页 · 本机识别"]);
    let list = docs(&s, f).unwrap();
    assert_eq!(list.iter().find(|d| d.path == "旧扫描.pdf").unwrap().error.as_deref(), Some(scans::NOTHING));
    assert!(next_pending(&s, &[f], &Space::of(&model, index::CHUNKS)).unwrap().is_none());
    let v = source_view(&s, source(&c, f).unwrap(), &Space::of(&model, index::CHUNKS)).unwrap();
    assert_eq!((v.files, v.scans, v.ready), (2, 1, 2));
    let hits = similar(&s, &[f], &Space::of(&model, index::CHUNKS), &embed::mock_vector("Recognized words of page 2"), 20, -1.0).unwrap();
    assert!(hits.iter().any(|h| h.path == "扫描.pdf" && h.label == "第 2 页 · 本机识别" && h.content.contains("page 2")));
    // reading it whole uses what was recognized
    let l = listed(&s, &Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, f).unwrap(), "生活".into())], skipped: vec![] }).unwrap().into_iter().find(|l| l.path == "扫描.pdf").unwrap();
    assert_eq!(whole(&c, Path::new(""), &sc, &l).unwrap().2.len(), 2);
}

/// "TILE" drawn as shapes: an SVG without words of its own.
const TILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="620" height="240"><rect width="620" height="240" fill="#fff"/><g fill="#000"><path d="M40 50h100v24h-38v116h-24v-116h-38z"/><path d="M180 50h24v140h-24z"/><path d="M250 50h24v116h76v24h-100z"/><path d="M400 50h100v24h-76v34h60v24h-60v34h76v24h-100z"/></g></svg>"##;

/// `TILE` as another kind of image.
fn drawn(dir: &Path, name: &str, format: &str) -> PathBuf {
    let (svg, out) = (dir.join("tile.svg"), dir.join(name));
    std::fs::write(&svg, TILE).unwrap();
    let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", format]).arg(&svg).arg("--out").arg(&out).output().unwrap();
    assert!(made.status.success() && out.is_file(), "{name}: {made:?}");
    out
}

/// srt, vtt, SVG with words, and every other kind of image (Vision for real): taken in, found, cited, opened.
#[test]
fn subtitles_and_every_kind_of_image_are_read_and_cited() {
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let sc = scans::tests::memory();
    let dir = crate::db::tests::temp_dir("kb-kinds");
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("周会.srt"), "1\n00:12:05,000 --> 00:12:08,000\n<i>押金在退房后退</i>\n\n2\n00:12:09,000 --> 00:12:12,000\n七天之内\n").unwrap();
    std::fs::write(root.join("讲座.vtt"), "WEBVTT\n\nNOTE 不算\n\nintro\n00:03.000 --> 00:05.000 align:start\n<v 林小柚>先讲租房</v>\n").unwrap();
    std::fs::write(root.join("流程.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg"><title>x</title><text>签合同</text></svg>"#).unwrap();
    std::fs::write(root.join("招牌.svg"), TILE).unwrap();
    let kinds = [("a.png", "png"), ("a.jpg", "jpeg"), ("a.heic", "heic"), ("a.tiff", "tiff"), ("a.avif", "avif"), ("a.bmp", "bmp")];
    for (name, format) in kinds {
        std::fs::rename(drawn(&dir, name, format), root.join(name)).unwrap();
    }
    std::fs::write(root.join("坏.bmp"), b"not a picture").unwrap();
    let two = std::process::Command::new("/usr/bin/tiffutil").arg("-cat").arg(root.join("a.tiff")).arg(root.join("a.tiff")).arg("-out").arg(root.join("两页.tiff")).output().unwrap();
    assert!(two.status.success(), "{two:?}");
    let lib = create_library(&c, "生活").unwrap();
    let f = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
    scan_one(&c, &s, f);
    assert_eq!(scans::adopt(&s, &sc, &[]).unwrap(), 8);
    let (rt, model) = mock_rt();
    let build = || tauri::async_runtime::block_on(build_with(&c, &s, &sc, Path::new(""), f, &rt, &model));
    build(); // the words that are there; the SVG drawn as shapes joins the queue
    while let Some((from, path)) = scans::tests::run_one(&sc, &[source(&c, f).unwrap()], Path::new(""), &scans::tests::real) {
        scans::build_again(&s, from, &path).unwrap();
    }
    build();
    let passages = |path: &str| -> Vec<(String, String)> {
        let mut st = s.prepare("SELECT k.label, k.content FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.path = ?1 ORDER BY k.ordinal").unwrap();
        st.query_map([path], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let one = |label: &str, content: &str| vec![(label.to_string(), content.to_string())];
    assert_eq!(passages("周会.srt"), one("00:12:05", "押金在退房后退\n七天之内"));
    assert_eq!(passages("讲座.vtt"), one("00:00:03", "林小柚：先讲租房"));
    assert_eq!(passages("流程.svg"), one("第 1 段", "签合同"));
    for name in kinds.iter().map(|k| k.0).chain(["招牌.svg"]) {
        assert_eq!(passages(name), one("本机识别", "TILE"), "{name}");
    }
    assert_eq!(passages("两页.tiff"), [("第 1 页 · 本机识别".to_string(), "TILE".to_string()), ("第 2 页 · 本机识别".to_string(), "TILE".to_string())]);
    let doc = |p: &str| docs(&s, f).unwrap().into_iter().find(|d| d.path == p).unwrap();
    assert_eq!(doc("坏.bmp").error.as_deref(), Some(scans::IMAGE_NOTHING));
    let v = source_view(&s, source(&c, f).unwrap(), &mock_space()).unwrap();
    assert_eq!((v.files, v.images, v.ready, v.pending, v.failed.len()), (2, 10, 2, 0, 0));
    // found by meaning, cited with the file it opens
    let src = source(&c, f).unwrap();
    let scope = Scope { libraries: vec!["生活".into()], sources: vec![(src.clone(), "生活".into())], skipped: vec![] };
    for (words, path) in [("押金在退房后退\n七天之内", "周会.srt"), ("签合同", "流程.svg"), ("TILE", "a.avif")] {
        let hits = similar(&s, &[f], &mock_space(), &embed::mock_vector(words), 20, -1.0).unwrap();
        let p = passage(hits.iter().find(|h| h.path == path).unwrap(), &scope);
        let kb = p.kb.unwrap();
        assert!((kb.source, kb.path.as_str()) == (f, path) && file_path(&src, &kb.path).unwrap().is_file(), "{path}");
    }
    // the list says which can be read; one is read whole and looked at
    let text = files_view(&s, &scope, &serde_json::json!({}), 4000).unwrap().text;
    assert!(text.contains("a.png（图片，字能读") && text.contains("坏.bmp（图片，没认出字") && !text.contains("读不了"), "{text}");
    let l = listed(&s, &scope).unwrap().into_iter().find(|l| l.path == "a.png").unwrap();
    assert_eq!(whole(&c, Path::new(""), &sc, &l).unwrap().2[0].content, "TILE");
    let look = |p: &str, args: serde_json::Value| picture(&root.join(p), &args, &dir.join("tmp"));
    assert_eq!(look("a.tiff", serde_json::json!({})).unwrap().0, None);
    assert_eq!(look("两页.tiff", serde_json::json!({ "page": 2 })).unwrap().0, Some((2, 2)));
    assert!(look("两页.tiff", serde_json::json!({ "page": 3 })).is_err());
}

/// A library made before 2.2.0: its images (listed, never read) and the kinds skipped then come in at the next scan.
/// One without words isn't recognized again, a changed one is; 停下 and a restart go on where it was; PDFs go first.
#[test]
fn an_older_library_catches_up_on_images() {
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let dir = crate::db::tests::temp_dir("kb-catch-up");
    let (root, data) = (dir.join("资料"), dir.join("ocr"));
    for d in [&root, &data] {
        std::fs::create_dir_all(d).unwrap();
    }
    for (name, format) in [("旧.png", "png"), ("空白.png", "png"), ("新.bmp", "bmp")] {
        std::fs::rename(drawn(&dir, name, format), root.join(name)).unwrap();
    }
    std::fs::write(root.join("空白.png"), crate::youzi::office::tests_png()).unwrap();
    std::fs::write(root.join("周会.srt"), "1\n00:00:01,000 --> 00:00:02,000\n先说分工\n").unwrap();
    std::fs::write(root.join("z.pdf"), scans::tests::scanned_pdf(&[""])).unwrap();
    let lib = create_library(&c, "生活").unwrap();
    let f = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
    // as the last version left it: the PNGs seen, the others not
    let (seen, _) = walk(&root).unwrap();
    apply_scan(&s, f, &seen.into_iter().filter(|x| x.path.ends_with(".png")).collect::<Vec<_>>()).unwrap();
    let (rt, model) = mock_rt();
    let sc = Scans::new(&data);
    let build = |sc: &Scans| tauri::async_runtime::block_on(build_with(&c, &s, sc, Path::new(""), f, &rt, &model));
    let doc = |p: &str| docs(&s, f).unwrap().into_iter().find(|d| d.path == p).unwrap();
    let scan = |sc: &Scans| {
        scan_one(&c, &s, f);
        scans::adopt(&s, sc, &[]).unwrap()
    };
    assert_eq!(scan(&sc), 3);
    build(&sc);
    assert!(doc("周会.srt").error.is_none() && doc("旧.png").error.as_deref() == Some(scans::IMAGE_WAITING));
    assert_eq!(scan(&sc), 0); // already waiting
    sc.unqueue(f, "旧.png").unwrap(); // the queue lost it
    sc.unqueue(f, "新.bmp").unwrap();
    assert_eq!(scan(&sc), 2);
    // 停下, then a restart: the queue is still there, and not paused
    sc.pause(f);
    assert!(sc.view().unwrap()[&f].paused);
    drop(sc);
    let sc = Scans::new(&data);
    let v = sc.view().unwrap();
    assert_eq!((v[&f].waiting, v[&f].paused), (4, false));
    let read = std::cell::RefCell::new(0);
    let run = |sc: &Scans, order: &mut Vec<String>| {
        let fake = |_: &engine_pdf::Document, _: u32, _: &engine_pdf::Cancel| {
            *read.borrow_mut() += 1;
            Ok(if order.last().is_some_and(|p| p == "z.pdf") { String::new() } else { "认出的字".to_string() })
        };
        let next = scans::tests::run_one(sc, &[source(&c, f).unwrap()], Path::new(""), &fake);
        next.map(|(from, path)| {
            scans::build_again(&s, from, &path).unwrap();
            order.push(path);
        })
    };
    let mut order = vec![];
    while run(&sc, &mut order).is_some() {}
    assert_eq!(order, ["z.pdf", "空白.png", "旧.png", "新.bmp"]);
    assert_eq!(scan(&sc), 0); // recognized, waiting only to be built
    build(&sc);
    assert!(doc("旧.png").error.is_none() && doc("空白.png").error.as_deref() == Some(scans::IMAGE_NOTHING));
    // nothing changed: nothing recognized again, not by 重新建立 either
    assert_eq!((scan(&sc), *read.borrow()), (0, 4));
    force(&s, f).unwrap();
    assert_eq!(scan(&sc), 3);
    while run(&sc, &mut order).is_some() {}
    build(&sc);
    assert_eq!(*read.borrow(), 4);
    assert_eq!(doc("空白.png").error.as_deref(), Some(scans::IMAGE_NOTHING));
    // other bytes: recognized again, found by its new words
    std::fs::copy(root.join("新.bmp"), root.join("空白.png")).unwrap();
    std::fs::write(root.join("旧.png"), TILE).unwrap(); // (bytes no other file has)
    assert_eq!(scan(&sc), 2);
    while run(&sc, &mut order).is_some() {}
    build(&sc);
    assert!(doc("空白.png").error.is_none());
    assert!(next_pending(&s, &[f], &mock_space()).unwrap().is_none());
}

#[test]
fn building_keeps_unchanged_passages_and_retrieval_ranks() {
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let dir = crate::db::tests::temp_dir("kb-build");
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(root.join("租房.md"), "# 押金\n租房合同的押金怎么退。\n\n# 周末\n周末去公园散步。").unwrap();
    std::fs::write(root.join("坏.pdf"), b"not a pdf").unwrap();
    std::fs::write(root.join("证书扫描.pdf"), crate::youzi::pdf::tests::sample_pdf(&[""])).unwrap();
    let lib = create_library(&c, "生活").unwrap();
    let f = add_folder(&c, lib, &root, &data).unwrap();
    scan_one(&c, &s, f);
    build_all(&c, &s, f);
    let list = docs(&s, f).unwrap();
    let model = mock_space();
    assert_eq!(list.len(), 3);
    assert!(list.iter().any(|d| d.path == "坏.pdf" && d.error.is_some() && d.fresh));
    assert!(list.iter().any(|d| d.path == "证书扫描.pdf" && is_scan(d.error.as_deref())));
    let good = list.iter().find(|d| d.path == "租房.md").unwrap().clone();
    assert!(good.fresh && good.made_in(&model));
    assert!(next_pending(&s, &[f], &model).unwrap().is_none());
    let v = source_view(&s, source(&c, f).unwrap(), &model).unwrap();
    // a scanned PDF is counted apart, like an image (by name only), not as unreadable
    assert_eq!((v.files, v.ready, v.pending, v.failed.len(), v.scans), (2, 1, 0, 1, 1));

    // retrieval: the passage about deposits ranks first, labelled with its file and section
    let sc = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, f).unwrap(), "生活".into())], skipped: vec![] };
    let hits = similar(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1).unwrap();
    assert_eq!(hits[0].label, "押金");
    let p = passage(&hits[0], &sc);
    assert_eq!((p.label.as_str(), p.kb.as_ref().unwrap().path.as_str(), p.kb.as_ref().unwrap().library.as_str()), ("租房.md · 押金", "租房.md", "生活"));
    assert!(similar(&s, &[f], &Space { model: "another-model".into(), ..model.clone() }, &embed::mock_vector("押金"), 6, 0.1).unwrap().is_empty());
    // other chunk rules or another dimension: the file is built again, its old passages aren't searched
    let newer = Space { chunks: model.chunks + 1, ..model.clone() };
    assert!(similar(&s, &[f], &newer, &embed::mock_vector("押金"), 6, 0.1).unwrap().is_empty());
    assert_eq!(next_pending(&s, &[f], &newer).unwrap().unwrap().path, "租房.md");
    assert_eq!(next_pending(&s, &[f], &Space { dimension: 1024, ..model.clone() }).unwrap().unwrap().path, "租房.md");
    assert_eq!(source_view(&s, source(&c, f).unwrap(), &newer).unwrap().ready, 0);
    // only under a sub-folder (Seeker's 公司资料)
    assert!(similar_under(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1, "别的公司/").unwrap().is_empty());
    assert_eq!(similar_under(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1, "租房").unwrap()[0].label, "押金");

    // touched without new bytes: only marked current; an edit keeps the unchanged passage's vector
    let first: Vec<u8> = s.query_row("SELECT vector FROM kb_chunks WHERE doc_id = ?1 AND label = '周末'", [good.id], |r| r.get(0)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(root.join("租房.md"), "# 押金\n租房合同的押金怎么退。\n\n# 周末\n周末去公园散步。").unwrap();
    assert!(scan_one(&c, &s, f));
    assert_eq!(next_pending(&s, &[f], &model).unwrap().unwrap().path, "租房.md");
    build_all(&c, &s, f);
    assert!(next_pending(&s, &[f], &model).unwrap().is_none());
    std::fs::write(root.join("租房.md"), "# 押金\n押金要在退房时结清。\n\n# 周末\n周末去公园散步。").unwrap();
    scan_one(&c, &s, f);
    build_all(&c, &s, f);
    let again: Vec<u8> = s.query_row("SELECT vector FROM kb_chunks WHERE doc_id = ?1 AND label = '周末'", [good.id], |r| r.get(0)).unwrap();
    assert_eq!(first, again);
    assert!(similar(&s, &[f], &model, &embed::mock_vector("退房时结清"), 1, 0.1).unwrap()[0].content.contains("退房"));

    // 重新建立 drops the passages until built again
    force(&s, f).unwrap();
    assert!(similar(&s, &[f], &model, &embed::mock_vector("押金"), 6, 0.0).unwrap().is_empty());
    build_all(&c, &s, f);
    assert!(!similar(&s, &[f], &model, &embed::mock_vector("押金"), 6, 0.1).unwrap().is_empty());

    // a web page is one doc read from its copy
    let page = files::store(&c, &dir.join("files"), &files::prepare_web("https://example.com/b", "租房指南", "# 合同\n合同要写清押金。")).unwrap();
    let w = add_web(&c, lib, page).unwrap();
    ensure_web(&s, w, 10).unwrap();
    build_all(&c, &s, w);
    let hits = similar(&s, &[w], &model, &embed::mock_vector("合同押金"), 6, 0.1).unwrap();
    assert_eq!((hits[0].path.as_str(), hits[0].label.as_str()), ("", "合同"));
    let sc = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, w).unwrap(), "生活".into())], skipped: vec![] };
    let p = passage(&hits[0], &sc);
    assert_eq!((p.label.as_str(), p.artifact_id), ("租房指南 · 合同", page));
    let kp = plan(&s, &sc, &model).unwrap();
    assert_eq!((kp.ready, kp.pending), (1, 0));
}

/// Against the real 8081 / 8082 services (both stopped before; started here and stopped at the end), on
/// a made-up folder in a temporary directory: build, ask, change a file, ask again.
///   POMELO_REAL_LLM=1 cargo test real_knowledge -- --ignored --nocapture   (POMELO_ASK='问题1|问题2')
#[test]
#[ignore]
fn real_knowledge() {
    if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
        return;
    }
    use crate::youzi::rerank;
    use crate::youzi::runtime::LlmPaths;
    let home = std::env::var("HOME").unwrap();
    let rt = Runtime::new(Mode::Real, LlmPaths::new(Path::new(&home)));
    let dir = crate::db::tests::temp_dir("real-kb");
    let root = dir.join("我的资料");
    for d in ["租房", "工作", "读书", "旅行", "English"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let write = |p: &str, t: &str| std::fs::write(root.join(p), t).unwrap();
    write("租房/看房记录.md", "# 看房记录\n\n## 10 月 5 日 · 朝阳区两居\n\n朝南，采光很好，离地铁 600 米，通勤 35 分钟。月租 6800，押一付三。中介说可以谈到 6500。\n\n## 10 月 12 日 · 海淀一居\n\n朝北，有点暗，但小区安静，楼下有菜市场。月租 5200，押二付一。房东自己住在隔壁楼。\n\n## 结论\n\n倾向朝阳那套，周末再去看一次晚上的噪音。");
    let txt = dir.join("合同.txt");
    std::fs::write(&txt, "租房合同要点\n押金在退房验收后 7 个工作日内无息退还，扣除欠费和损坏赔偿。\n房屋自然损耗和家电故障由房东负责维修，人为损坏由租客承担。\n租期一年，提前退租需提前 30 天书面通知，并支付一个月租金作为违约金。\n水电燃气在入住当天抄表，物业费由房东承担。").unwrap();
    assert!(std::process::Command::new("/usr/bin/textutil").args(["-convert", "docx", "-output"]).arg(root.join("租房/合同要点.docx")).arg(&txt).status().unwrap().success());
    write("工作/周报-第41周.md", "# 第 41 周周报\n\n## 完成\n\n- Pomelo 知识库的方案定了：库里放文件夹和网页，文件夹原地读，只重算变了的文件。\n- 后台每 10 分钟扫一遍修改时间。\n\n## 下周\n\n- 做助手的框架和翻译。\n- 准备季度汇报的幻灯片。");
    write("工作/面试准备.txt", "面试准备清单\n1. 用 STAR 法准备三个项目故事：情境、任务、行动、结果。\n2. 想好为什么离开上一家公司，说成长而不是抱怨。\n3. 反问环节问团队的工作方式和三个月内的期望。\n4. 带两份打印的简历，提前 15 分钟到。");
    write("读书/读书笔记.md", "# 读书笔记\n\n## 《百年孤独》\n\n布恩迪亚家族七代人在马孔多的兴衰，魔幻现实主义。最喜欢的是开头冰块那一段。\n\n## 《三体》\n\n黑暗森林法则：宇宙就是一座黑暗森林，每个文明都是带枪的猎人。");
    let mut csv = String::from("日期,地点,项目,金额\n");
    for i in 1..=260 {
        let (place, item) = match i {
            137 => ("伏见稻荷大社", "千本鸟居，门票免费，早上七点去人少"),
            201 => ("岚山", "竹林小径和小火车，小火车票 880 日元"),
            _ => ("便利店", "饮料和饭团"),
        };
        csv.push_str(&format!("2026-11-{:02},{place},{item},{}\n", 1 + i % 7, 300 + i));
    }
    write("旅行/京都消费.csv", &csv);
    write("English/deploy.md", "# Deployment checklist\n\nBefore deploying to production: run the migrations on a copy of the database, check the health endpoint, and keep the previous build for a quick rollback.");
    std::fs::write(root.join("English/leave-policy.pdf"), crate::youzi::pdf::tests::sample_pdf(&["Annual leave: every employee gets 15 days per year.", "Unused days can be carried over until March 31."])).unwrap();
    std::fs::write(root.join("扫描件.pdf"), b"%PDF-1.4 not really a pdf").unwrap();
    std::fs::write(root.join("照片.png"), b"png").unwrap();

    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let lib = create_library(&c, "我的资料").unwrap();
    let src = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
    let scope = Scope { libraries: vec!["我的资料".into()], sources: vec![(super::source(&c, src).unwrap(), "我的资料".into())], skipped: vec![] };
    let mut problems: Vec<String> = vec![];
    tauri::async_runtime::block_on(async {
        let t = std::time::Instant::now();
        let (seen, _) = walk(&root).unwrap();
        apply_scan(&s, src, &seen).unwrap();
        println!("scan: {} files in {:.2} s", seen.len(), t.elapsed().as_secs_f32());
        let model = rt.ensure(Svc::Embedding).await.unwrap();
        let rerank_model = rt.ensure(Svc::Rerank).await.unwrap();
        let t = std::time::Instant::now();
        let (embedded, _) = build_source(&c, &s, src, &rt, &model).await;
        println!("build: {embedded} passages in {:.1} s ({})", t.elapsed().as_secs_f32(), model.key);
        let v = source_view(&s, super::source(&c, src).unwrap(), &Space::of(&model, index::CHUNKS)).unwrap();
        println!("files {} · ready {} · pending {} · failed {:?}", v.files, v.ready, v.pending, v.failed.iter().map(|f| format!("{}：{}", f.path, f.error)).collect::<Vec<_>>());
        if (v.files, v.ready, v.failed.len()) != (9, 8, 1) {
            problems.push(format!("expected 9 files, 8 ready, 1 failed; got {} / {} / {}", v.files, v.ready, v.failed.len()));
        }
        // a question: the pool by similarity, reordered by the rerank model (what `retrieve` does)
        let ask = |q: String| {
            let (rt, model, rerank_model, s, scope) = (&rt, &model, &rerank_model, &s, &scope);
            async move {
                let t = std::time::Instant::now();
                let qv = embed::embed(rt, model, std::slice::from_ref(&q), Input::PassageQuery).await.map_err(String::from).unwrap().remove(0);
                let ids: Vec<i64> = scope.ids().into_iter().collect();
                let pool: Vec<Passage> = similar(s, &ids, &Space::of(model, index::CHUNKS), &qv, index::POOL, index::POOL_MIN).unwrap().iter().map(|h| passage(h, scope)).collect();
                let texts: Vec<String> = pool.iter().map(|p| format!("{}\n{}", p.label, p.content)).collect();
                let scores = rerank::scores(rt, rerank_model, &q, &texts).await.unwrap();
                let picked = rerank::order(&pool, &scores, index::LIMIT);
                println!("\n==== {q}  ({:.1} s, pool {})", t.elapsed().as_secs_f32(), pool.len());
                for p in &picked {
                    let i = pool.iter().position(|x| x == p).unwrap();
                    println!("  {:.3}  {}  {}", scores[i], p.label, p.content.replace('\n', " ").chars().take(50).collect::<String>());
                }
                picked
            }
        };
        let expect = [
            ("押金什么时候能退", "合同要点.docx"),
            ("租的房子家电坏了谁来修", "合同要点.docx"),
            ("我看过的房子里哪套采光好", "看房记录.md"),
            ("知识库这周做到哪了", "周报-第41周.md"),
            ("面试前要准备什么", "面试准备.txt"),
            ("京都哪天去的伏见稻荷", "京都消费.csv"),
            ("how many days of annual leave do I get", "leave-policy.pdf"),
            ("黑暗森林是什么意思", "读书笔记.md"),
        ];
        let asks: Vec<(String, Option<&str>)> = match std::env::var("POMELO_ASK") {
            Ok(a) => a.split('|').map(|q| (q.to_string(), None)).collect(),
            Err(_) => expect.iter().map(|(q, f)| (q.to_string(), Some(*f))).collect(),
        };
        for (q, want) in asks {
            let picked = ask(q.clone()).await;
            if let Some(f) = want {
                if !picked.first().is_some_and(|p| p.label.starts_with(f)) {
                    problems.push(format!("「{q}」: expected {f} first"));
                }
            }
        }
        // an edit: only the changed passages are embedded again, and the new text is found
        std::thread::sleep(std::time::Duration::from_millis(20));
        write("租房/看房记录.md", "# 看房记录\n\n## 10 月 5 日 · 朝阳区两居\n\n朝南，采光很好，离地铁 600 米，通勤 35 分钟。月租 6800，押一付三。中介说可以谈到 6500。\n\n## 10 月 12 日 · 海淀一居\n\n朝北，有点暗，但小区安静，楼下有菜市场。月租 5200，押二付一。房东自己住在隔壁楼。\n\n## 结论\n\n10 月 19 日签了朝阳那套，月租谈到 6500，11 月 1 日搬家。");
        let (seen, _) = walk(&root).unwrap();
        apply_scan(&s, src, &seen).unwrap();
        let pending = next_pending(&s, &[src], &Space::of(&model, index::CHUNKS)).unwrap().map(|d| d.path);
        let (embedded, kept) = build_source(&c, &s, src, &rt, &model).await;
        println!("\nafter an edit: pending {pending:?}, embedded {embedded}, kept {kept}");
        if pending.as_deref() != Some("租房/看房记录.md") || embedded == 0 {
            problems.push("the edited file was not rebuilt".into());
        }
        let picked = ask("最后租了哪套房子，什么时候搬家".into()).await;
        if !picked.first().is_some_and(|p| p.content.contains("11 月 1 日")) {
            problems.push("the edited passage was not found first".into());
        }
        // touched, same bytes: nothing to embed
        let bytes = std::fs::read(root.join("工作/面试准备.txt")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root.join("工作/面试准备.txt"), &bytes).unwrap();
        let (seen, _) = walk(&root).unwrap();
        apply_scan(&s, src, &seen).unwrap();
        let (embedded, _) = build_source(&c, &s, src, &rt, &model).await;
        println!("touched without a change: embedded {embedded}");
        if embedded != 0 {
            problems.push("an unchanged file was embedded again".into());
        }
        rt.stop_started().await;
        let t = std::time::Instant::now();
        for svc in [Svc::Embedding, Svc::Rerank] {
            loop {
                rt.service_refresh(svc, true).await;
                if rt.service_status(svc).state == ServiceState::Stopped || t.elapsed() > std::time::Duration::from_secs(20) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            println!("{} stopped: {}", svc.label(), rt.service_status(svc).state == ServiceState::Stopped);
        }
    });
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Tables built before youzi v56 (old row numbers): once, their docs (a folder's table files, table copies) lose their
/// passages and are built again; other docs, and later scans, leave them.
#[test]
fn old_tables_are_built_again_once() {
    let s = crate::search::store::tests::memory_db();
    s.execute_batch(
        "INSERT INTO kb_docs (id, source_id, path, size, mtime, sha256, model, fresh) VALUES
           (1, 1, '子/表.XLSX', 1, 1, 'a', 'm', 1), (2, 1, 'a.md', 1, 1, 'b', 'm', 1), (3, 2, '', 1, 0, 'c', 'm', 1), (4, 3, '', 1, 0, 'd', 'm', 1);
         INSERT INTO kb_chunks (doc_id, ordinal, segment, label, content, vector) SELECT id, 0, 0, 'l', 'x', x'00' FROM kb_docs;",
    )
    .unwrap();
    let state = |s: &Connection| -> Vec<(i64, Option<String>, i64)> {
        let mut st = s.prepare("SELECT d.fresh, d.sha256, (SELECT count(*) FROM kb_chunks WHERE doc_id = d.id) FROM kb_docs d ORDER BY d.id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<Result<_, _>>().unwrap()
    };
    rebuild_old_tables(&s, &[2]).unwrap();
    assert_eq!(state(&s), [(0, None, 0), (1, Some("b".into()), 1), (0, None, 0), (1, Some("d".into()), 1)]);
    s.execute("UPDATE kb_docs SET fresh = 1, sha256 = 'new'", []).unwrap();
    rebuild_old_tables(&s, &[2]).unwrap();
    assert!(state(&s).iter().all(|d| d.0 == 1));
}

/// Attached pictures and scans (the Inbox's): recognized right away and before the folders', found, cited, opened; those
/// attached before 2.2.0 catch up; what was recognized goes with the attachment, and never comes from a 私密 子对话.
#[test]
fn inbox_pictures_and_scans_are_recognized_and_go_with_the_attachment() {
    use crate::youzi::{cite::Sources, library, storage, talk};
    let dir = crate::db::tests::temp_dir("kb-inbox-words");
    let st = AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
    let (files, sc) = (dir.join("files"), st.youzi.scans.clone());
    let png = |name: &str| std::fs::read(drawn(&dir, name, name.rsplit_once('.').map(|x| if x.1 == "jpg" { "jpeg" } else { x.1 }).unwrap())).unwrap();
    // a folder with a scan and a picture, waiting already
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("手册.pdf"), scans::tests::scanned_pdf(&["", "", ""])).unwrap();
    std::fs::write(root.join("招牌.bmp"), png("招牌.bmp")).unwrap();
    let folder = st.youzi.with_db(|c| { let lib = create_library(c, "生活")?; add_folder(c, lib, &root, &dir.join("data")) }).unwrap();
    // attached before 2.2.0: listed as unreadable, or by the sentence its message has
    let attach = |session: i64, name: &str, bytes: &[u8]| st.youzi.with_db(|c| { let a = files::tests::add(c, &dir, name, bytes); inbox_attach(c, session, &[a]).map(|s| (a, s)) }).unwrap();
    let main = st.youzi.with_db(|c| talk::main_id(c)).unwrap();
    let (_, old_scan) = attach(main, "旧扫描.pdf", &scans::tests::scanned_pdf(&["", ""]));
    let (_, old_picture) = attach(main, "旧图.jpg", &png("旧图.jpg"));
    let (_, page) = attach(main, "旧文.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Rent is due on the fifth of every month, by bank transfer."]));
    let (old_scan, old_picture, page) = (old_scan[0], old_picture[0], page[0]);
    let space = mock_space();
    let (rt, model) = mock_rt();
    for id in [old_scan, old_picture, page] {
        st.youzi.with_db(|c| st.search.with_db(|s| {
            ensure_web(s, id, 1)?;
            Ok(tauri::async_runtime::block_on(build_source(c, s, id, &rt, &model))) // (from the text it was stored with)
        })).unwrap();
    }
    st.search.with_db(|s| s.execute("UPDATE kb_docs SET error = '没有可以建立索引的文字' WHERE source_id = ?1", [old_picture]).map_err(err)).unwrap();
    let all = || st.youzi.with_db(|c| sources(c, None)).unwrap();
    let build = |id: i64| st.youzi.with_db(|c| st.search.with_db(|s| Ok(tauri::async_runtime::block_on(build_with(c, s, &sc, &files, id, &rt, &model))))).unwrap();
    let view = |id: i64| st.search.with_db(|s| source_view(s, all().into_iter().find(|x| x.id == id).unwrap(), &space)).unwrap();
    let passages = |id: i64| -> Vec<(String, String)> {
        st.search.with_db(|s| {
            let mut q = s.prepare("SELECT k.label, k.content FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.source_id = ?1 ORDER BY k.ordinal").map_err(err)?;
            let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)
        }).unwrap()
    };
    assert!(passages(old_scan)[0].1.contains("可能是扫描件"));
    let made = || st.search.with_db(|s| s.query_row("SELECT max(k.rowid) FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.source_id = ?1", [page], |r| r.get::<_, i64>(0)).map_err(err)).unwrap();
    let first_made = made();
    scan_now(&st).unwrap();
    build(folder);
    // sent now: a receipt, a scan, a picture without words, a recording
    let (receipt, r) = attach(main, "收据.png", &png("收据.png"));
    let (lease, l) = attach(main, "租约.pdf", &scans::tests::scanned_pdf(&["", "", "", ""]));
    let (_, b) = attach(main, "空白.png", &crate::youzi::office::tests_png());
    assert!(attach(main, "周会.m4a", b"sound").1.is_empty());
    let (r, l, b) = (r[0], l[0], b[0]);
    let first = st.search.with_db(|s| unread(s, &all(), &[r, l, b])).unwrap();
    assert_eq!(first, [r, l, b]);
    sc.queue_first(&first).unwrap();
    scan_now(&st).unwrap();
    assert_eq!((view(r).pending, view(r).blank, sc.view().unwrap()[&r].waiting), (0, 0, 1));
    // recognized in this order: sent just now, then every scan, then every picture; a restart meanwhile keeps it
    let read = std::cell::RefCell::new(0);
    let words = |_: &engine_pdf::Document, page: u32, _: &engine_pdf::Cancel| { *read.borrow_mut() += 1; Ok::<_, String>(format!("Page {page}: the deposit comes back")) };
    let nothing = |_: &engine_pdf::Document, _: u32, _: &engine_pdf::Cancel| { *read.borrow_mut() += 1; Ok::<_, String>(String::new()) };
    let run = |ocr: &dyn Fn(&engine_pdf::Document, u32, &engine_pdf::Cancel) -> Result<String, String>| {
        let done = scans::tests::run_one(&sc, &all(), &files, ocr);
        if let Some((id, path)) = &done {
            st.search.with_db(|s| scans::build_again(s, *id, path)).unwrap();
        }
        done.map(|(id, path)| if path.is_empty() { id } else { folder })
    };
    assert_eq!([run(&scans::tests::real), run(&words), run(&nothing)], [Some(r), Some(l), Some(b)]);
    assert_eq!([run(&words), run(&words), run(&words)], [Some(old_scan), Some(page), Some(folder)]);
    let mut last = [run(&words), run(&words)];
    last.sort();
    let mut pictures = [Some(folder), Some(old_picture)];
    pictures.sort();
    assert_eq!((last, run(&words)), (pictures, None));
    for id in [folder, old_scan, old_picture, page, r, l, b] {
        build(id);
    }
    assert_eq!(passages(r), [("本机识别".to_string(), "TILE".to_string())]);
    assert_eq!(passages(l).len(), 4);
    assert_eq!(passages(old_scan).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["第 1 页 · 本机识别", "第 2 页 · 本机识别"]);
    assert_eq!((passages(old_picture).len(), made()), (1, first_made)); // (its own words unchanged: not made again)
    let v = view(b);
    assert_eq!((v.blank, v.pending, v.failed.len()), (1, 0, 0));
    // found, cited, opened as its page
    let side = st.youzi.with_db(|c| library::create(c, "丙", "", None)).unwrap();
    let scope = |cloud| st.youzi.with_db(|c| tool_scope(c, side, cloud)).unwrap().unwrap();
    let find = |scope: &Scope, words: &str| -> Vec<Passage> {
        let ids: Vec<i64> = scope.ids().into_iter().collect();
        st.search.with_db(|s| similar(s, &ids, &space, &embed::mock_vector(words), 50, -1.0)).unwrap().iter().map(|h| passage(h, scope)).collect()
    };
    let from = |found: &[Passage], id: i64| found.iter().find(|p| p.kb.as_ref().is_some_and(|k| k.source == id)).cloned();
    let p = from(&find(&scope(true), "TILE"), r).unwrap();
    assert_eq!((p.label.as_str(), p.artifact_id, p.content.as_str()), ("收据.png · 本机识别", receipt, "TILE"));
    let mut cited = Sources::default();
    for p in find(&scope(true), "Page 3: the deposit comes back") {
        cited.knowledge(&p);
    }
    let c = cited.0.iter().find(|s| s.title == "租约.pdf · 第 3 页 · 本机识别").unwrap();
    assert_eq!((c.artifact_id, c.pdf_page, c.kb_source), (Some(lease), Some(3), Some(l)));
    assert!(st.youzi.with_db(|c| files::path_of(c, &files, lease)).unwrap().is_file());
    // the tool's list, and one read whole
    let text = st.search.with_db(|s| files_view(s, &scope(true), &serde_json::json!({}), 4000)).unwrap().text;
    assert!(text.contains("收据.png（图片，字能读") && text.contains("空白.png（图片，没认出字") && text.contains("租约.pdf（PDF"), "{text}");
    let listed = st.search.with_db(|s| listed(s, &scope(true))).unwrap();
    let whole_of = |name: &str| st.youzi.with_db(|c| whole(c, &files, &sc, listed.iter().find(|l| l.shown == name).unwrap()));
    assert_eq!(whole_of("收据.png").unwrap().2[0].content, "TILE");
    assert!(whole_of("空白.png").unwrap_err().contains(scans::IMAGE_NOTHING));
    // 「发给云端」 off: not for a cloud model
    st.youzi.with_db(|c| set_cloud(c, r, false)).unwrap();
    assert!(from(&find(&scope(true), "TILE"), r).is_none() && from(&find(&scope(false), "TILE"), r).is_some());
    // nothing is recognized twice, not by sending it again, by 重新建立 or by scanning
    let reads = *read.borrow();
    scan_now(&st).unwrap();
    assert!(st.search.with_db(|s| unread(s, &all(), &[r, l, b])).unwrap().is_empty() && run(&words).is_none());
    st.search.with_db(|s| force(s, b)).unwrap();
    scan_now(&st).unwrap();
    assert_eq!((run(&words), run(&words)), (Some(b), None));
    build(b);
    assert_eq!((*read.borrow(), view(b).blank), (reads, 1));
    // deleting the attachment, or taking one out: not found, its index and what was read of it gone; a file in the folder
    // with the same bytes as one keeps its own
    let kept = |bytes: &[u8], image: bool| if image { sc.read_image(bytes).unwrap().segments.len() } else { sc.read(bytes).unwrap().segments.len() };
    let (receipt_bytes, lease_bytes) = (std::fs::read(st.youzi.with_db(|c| files::path_of(c, &files, receipt)).unwrap()).unwrap(), std::fs::read(st.youzi.with_db(|c| files::path_of(c, &files, lease)).unwrap()).unwrap());
    assert_eq!((kept(&receipt_bytes, true), kept(&lease_bytes, false)), (1, 4));
    std::fs::write(root.join("租约副本.pdf"), &lease_bytes).unwrap();
    scan_now(&st).unwrap();
    build(folder);
    st.youzi.with_db(|c| storage::delete_file(c, &files, receipt)).unwrap();
    st.youzi.with_db(|c| remove_source(c, l)).unwrap();
    assert!(from(&find(&scope(false), "TILE"), r).is_none());
    drop_gone(&st).unwrap();
    assert!(passages(r).is_empty() && passages(l).is_empty());
    assert_eq!((kept(&receipt_bytes, true), kept(&lease_bytes, false)), (0, 4));
    std::fs::remove_file(root.join("租约副本.pdf")).unwrap();
    scan_now(&st).unwrap(); // (its doc goes)
    drop_gone(&st).unwrap();
    assert_eq!(kept(&lease_bytes, false), 0);
    // a 子对话 made 私密: what only it brought goes too, half recognized or not; one sent in it later never comes in
    let photo = png("私.tiff");
    let private = st.youzi.with_db(|c| library::create(c, "日记", "", None)).unwrap();
    let id = st.youzi.with_db(|c| {
        let a = files::tests::add(c, &dir, "私.tiff", &photo);
        c.execute("INSERT INTO messages (session_id, role, content, state) VALUES (?1, 'user', 'q', 'complete')", [private]).map_err(err)?;
        c.execute("INSERT INTO message_attachments (message_id, artifact_id, position) VALUES (?1, ?2, 0)", params![c.last_insert_rowid(), a]).map_err(err)?;
        inbox_attach(c, private, &[a])
    }).unwrap()[0];
    sc.queue_first(&[id]).unwrap();
    assert_eq!(run(&words), Some(id));
    assert_eq!(kept(&photo, true), 1);
    sc.queue_first(&[id]).unwrap();
    st.youzi.with_db(|c| library::set_private(c, private, true)).unwrap();
    drop_gone(&st).unwrap();
    assert!(!sc.is_queued(id, "").unwrap() && kept(&photo, true) == 0 && run(&words).is_none());
    assert!(attach(private, "又一张.png", &crate::youzi::office::tests_png()).1.is_empty());
}

/// A copy taken out of the Inbox and another of the same size attached before anything was tidied: the new one never
/// goes by what was read of the old one, and a build still running for the old one writes nothing.
#[test]
fn a_new_copy_never_answers_with_a_gone_ones_words() {
    let dir = crate::db::tests::temp_dir("kb-reused");
    let st = AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
    let (files, sc, space, (rt, model)) = (dir.join("files"), st.youzi.scans.clone(), mock_space(), mock_rt());
    let main = st.youzi.with_db(|c| crate::youzi::talk::main_id(c)).unwrap();
    let png = crate::youzi::office::tests_png();
    let attach = |name: &str, last: &[u8]| st.youzi.with_db(|c| { let a = files::tests::add(c, &dir, name, &[&png[..], last].concat()); inbox_attach(c, main, &[a]) }).unwrap()[0];
    let run = |words: &'static str| {
        let all = st.youzi.with_db(|c| sources(c, None)).unwrap();
        let (id, path) = scans::tests::run_one(&sc, &all, &files, &|_, _, _| Ok(words.into())).unwrap();
        st.search.with_db(|s| scans::build_again(s, id, &path)).unwrap();
        st.youzi.with_db(|c| st.search.with_db(|s| Ok(tauri::async_runtime::block_on(build_with(c, s, &sc, &files, id, &rt, &model))))).unwrap();
    };
    let found = |id: i64| st.search.with_db(|s| similar(s, &[id], &space, &embed::mock_vector("the lease"), 5, -1.0)).unwrap().into_iter().map(|h| h.content).collect::<Vec<_>>();
    let old = attach("租约.png", b"1");
    scan_now(&st).unwrap();
    run("the lease of the flat");
    assert_eq!(found(old), ["the lease of the flat"]);
    let doc = st.search.with_db(|s| docs(s, old)).unwrap().remove(0);
    st.youzi.with_db(|c| remove_source(c, old)).unwrap();
    let new = attach("菜单.png", b"2");
    assert!(found(new).is_empty(), "before the scan");
    scan_now(&st).unwrap();
    assert!(found(new).is_empty() && sc.is_queued(new, "").unwrap());
    // the old one's build ends only now
    st.search.with_db(|s| save(s, &doc, "x", &space, &[Made { segment: 0, label: String::new(), content: "the lease of the flat".into(), vector: vectors::to_blob(&vectors::quantize(&embed::mock_vector("the lease"))) }])).unwrap();
    assert!(found(new).is_empty() && found(old).is_empty());
    run("noodles");
    assert_eq!(found(new), ["noodles"]);
}

/// ocr.db made again alone (broken, deleted) while search.db stays: what was recognized is recognized again, a scan and an
/// image, one without words and one still waiting.
#[test]
fn an_ocr_db_made_again_has_everything_recognized_again() {
    let dir = crate::db::tests::temp_dir("kb-ocr-again");
    let files = dir.join("files");
    let open = || AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
    let (rt, model) = mock_rt();
    let build = |st: &AppState, id: i64| st.youzi.with_db(|c| st.search.with_db(|s| Ok(tauri::async_runtime::block_on(build_with(c, s, &st.youzi.scans, &files, id, &rt, &model))))).unwrap();
    let st = open();
    let main = st.youzi.with_db(|c| crate::youzi::talk::main_id(c)).unwrap();
    let png = crate::youzi::office::tests_png();
    let ids = st.youzi.with_db(|c| {
        let scan = |n: usize| scans::tests::scanned_pdf(&vec![""; n]);
        let all: Vec<i64> = [("图.png", png.clone()), ("空.png", [&png[..], b"2"].concat()), ("扫描.pdf", scan(1)), ("空白.pdf", scan(2)), ("没认完.pdf", scan(3))].iter().map(|(n, b)| files::tests::add(c, &dir, n, b)).collect();
        inbox_attach(c, main, &all)
    }).unwrap();
    scan_now(&st).unwrap();
    ids.iter().for_each(|id| { build(&st, *id); });
    let all = |st: &AppState| st.youzi.with_db(|c| sources(c, None)).unwrap();
    let recognize = |st: &AppState, times: usize| for _ in 0..times {
        let said = std::cell::Cell::new(0);
        let (id, path) = scans::tests::run_one(&st.youzi.scans, &all(st), &files, &|d, _, _| { said.set(d.page_count()); Ok(String::new()) }).unwrap();
        // (words on the first image and the one-page scan)
        if id == ids[0] || id == ids[2] {
            st.youzi.scans.with_db(|c| c.execute("UPDATE pages SET text = 'the words of it' WHERE page = 1 AND sha256 IN (SELECT ?1)", [st.youzi.with_db(|y| y.query_row("SELECT a.sha256 FROM artifacts a JOIN kb_sources k ON k.artifact_id = a.id WHERE k.id = ?1", [id], |r| r.get::<_, String>(0)).map_err(err))?]).map_err(err)).unwrap();
        }
        st.search.with_db(|s| scans::build_again(s, id, &path)).unwrap();
        build(st, id);
    };
    // the last scan is left waiting
    recognize(&st, 2);
    st.youzi.scans.queue_first(&ids[..2]).unwrap();
    recognize(&st, 2);
    let queued = |st: &AppState| st.youzi.scans.view().unwrap().values().filter(|v| v.waiting > 0).count();
    let errors = |st: &AppState| ids.iter().map(|id| st.search.with_db(|s| docs(s, *id)).unwrap()[0].error.clone()).collect::<Vec<_>>();
    assert_eq!(errors(&st), [None, Some(scans::IMAGE_NOTHING.to_string()), None, Some(scans::NOTHING.into()), Some(scans::WAITING.into())]);
    assert_eq!(queued(&st), 1);
    // nothing lost: a restart and a scan queue nothing more
    drop(st);
    let st = open();
    scan_now(&st).unwrap();
    assert_eq!(queued(&st), 1);
    drop(st);
    crate::db::remove_files(&dir.join("ocr.db"));
    let st = open();
    scan_now(&st).unwrap();
    assert_eq!(queued(&st), 5, "{:?}", errors(&st));
    recognize(&st, 5);
    scan_now(&st).unwrap();
    assert_eq!(queued(&st), 0);
    assert_eq!(errors(&st), [None, Some(scans::IMAGE_NOTHING.to_string()), None, Some(scans::NOTHING.into()), Some(scans::NOTHING.into())]);
}

/// Subtitles stored before 2.2.0 (cut like any text): cut again by their times, once, and indexed again; sent again too.
#[test]
fn subtitles_stored_before_get_their_times() {
    let dir = crate::db::tests::temp_dir("kb-old-subtitles");
    let st = AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
    let (files, sc, (rt, model)) = (dir.join("files"), st.youzi.scans.clone(), mock_rt());
    // (the helper's folder is the App's)
    std::fs::create_dir_all(&files).unwrap();
    std::os::unix::fs::symlink(&files, st.youzi.files_dir()).unwrap();
    let main = st.youzi.with_db(|c| crate::youzi::talk::main_id(c)).unwrap();
    let srt = b"1\n00:12:05,000 --> 00:12:08,000\nthe deposit comes back\n";
    let (a, id) = st.youzi.with_db(|c| {
        let a = files::tests::add(c, &dir, "课.srt", srt);
        // as stored then
        c.execute("UPDATE artifact_segments SET heading = NULL, content = ?2 WHERE artifact_id = ?1", params![a, String::from_utf8_lossy(srt)]).map_err(err)?;
        Ok((a, inbox_attach(c, main, &[a])?[0]))
    }).unwrap();
    let build = || st.youzi.with_db(|c| st.search.with_db(|s| Ok(tauri::async_runtime::block_on(build_with(c, s, &sc, &files, id, &rt, &model))))).unwrap();
    let passages = || st.search.with_db(|s| { let mut q = s.prepare("SELECT k.label, k.content FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.source_id = ?1").map_err(err)?; let rows = q.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(err)?; rows.collect::<Result<Vec<_>, _>>().map_err(err) }).unwrap();
    // indexed then
    st.search.with_db(|s| {
        let sha = crate::youzi::pdf::sha256_hex(srt);
        s.execute("INSERT INTO kb_docs (source_id, path, size, mtime) VALUES (?1, '', ?2, 0)", params![id, srt.len() as i64]).map_err(err)?;
        let doc = docs(s, id)?.remove(0);
        save(s, &doc, &sha, &mock_space(), &[Made { segment: 0, label: String::new(), content: String::from_utf8_lossy(srt).into(), vector: vectors::to_blob(&vectors::quantize(&embed::mock_vector("x"))) }])
    }).unwrap();
    let cut = vec![("00:12:05".to_string(), "the deposit comes back".to_string())];
    scan_now(&st).unwrap();
    build();
    assert_eq!(passages(), cut);
    // once
    let made = || st.search.with_db(|s| s.query_row("SELECT max(rowid) FROM kb_chunks", [], |r| r.get::<_, i64>(0)).map_err(err)).unwrap();
    let first = made();
    scan_now(&st).unwrap();
    build();
    assert_eq!((passages(), made()), (cut, first));
    // sent again: the same copy, with its times
    st.youzi.with_db(|c| {
        assert_eq!(files::tests::add(c, &dir, "课.srt", srt), a);
        assert_eq!(files::segments(c, a)?[0].heading.as_deref(), Some("00:12:05"));
        Ok(())
    }).unwrap();
}

#[test]
fn ppt_and_images_use_only_the_allowed_library_sources() {
    use crate::youzi::skills::{enginekit::Allowed, toolbox};
    let c = memory_db();
    let s = crate::search::store::tests::memory_db();
    let dir = crate::db::tests::temp_dir("kb-engine-files");
    let root = dir.join("资料");
    std::fs::create_dir_all(&root).unwrap();
    let (_, deck) = engine_ppt::samples::all().into_iter().find(|(n, _)| *n == "report.pptx").unwrap();
    std::fs::write(root.join("报告.pptx"), deck).unwrap();
    std::fs::write(root.join("插图.png"), b"image").unwrap();
    let lib = create_library(&c, "工作").unwrap();
    let folder = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
    scan_one(&c, &s, folder);
    let inbox = add_file(&c, add(&c, &dir, "截图.png", b"picture"), false).unwrap();
    ensure_web(&s, inbox, 7).unwrap();
    set_cloud(&c, folder, false).unwrap();
    set_cloud(&c, inbox, true).unwrap();
    let session = crate::youzi::talk::main_id(&c).unwrap();
    for cloud in [false, true] {
        let scope = tool_scope(&c, session, cloud).unwrap().unwrap();
        let files: Vec<_> = listed(&s, &scope).unwrap().into_iter().filter_map(|l| Allowed::from_kb(l, &dir.join("files"))).collect();
        assert!(files.iter().any(|a| a.id == "截图.png" && std::fs::read(&a.path).unwrap() == b"picture"));
        assert_eq!(files.iter().any(|a| a.id == "资料/插图.png" && a.path == root.canonicalize().unwrap().join("插图.png")), !cloud);
        let editable = toolbox::editable(&c, Some(&s), &[], None, Some(&scope));
        assert_eq!(editable.iter().any(|f| f.name == "资料/报告.pptx"), !cloud);
        assert!(!editable.iter().any(|f| f.name.ends_with(".png")));
    }
}
