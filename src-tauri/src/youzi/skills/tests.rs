use super::*;
use crate::youzi::store::tests::memory_db;

/// Each flow (the skills', 年度总结's, the 子代理's in 柚子手册) starts and ends with a step, and a branch goes on at / a loop
/// goes back to one of its own steps.
#[test]
fn every_flow_joins_its_own_steps() {
    for (name, flow) in SKILLS.iter().map(|s| (s.name, s.flow)).chain([("年度总结", crate::youzi::yearly::FLOW)]).chain(crate::youzi::handbook::FLOWS) {
        let steps: Vec<&str> = flow.iter().filter_map(|f| if let Flow::Step { text } = f { Some(*text) } else { None }).collect();
        assert!(matches!(flow.first(), Some(Flow::Step { .. })) && matches!(flow.last(), Some(Flow::Step { .. })), "{name}");
        for f in flow {
            match f {
                Flow::Check { join, side, .. } => assert!((join.is_empty() || steps.contains(join)) && !side.is_empty(), "{name}: {join}"),
                Flow::Again { back, .. } => assert!(steps.contains(back), "{name}: {back}"),
                Flow::Step { .. } => {}
            }
        }
    }
}

/// The flows as JSON for mockIpc.ts (`cargo test skill_flows_json -- --ignored --nocapture`).
#[test]
#[ignore]
fn skill_flows_json() {
    for skill in SKILLS {
        println!("FLOW {} {}", skill.key, serde_json::to_string(skill.flow).unwrap());
    }
    println!("FLOW yearly {}", serde_json::to_string(crate::youzi::yearly::FLOW).unwrap());
}

#[test]
fn switches_default_and_change() {
    let c = memory_db();
    // on by default; each on its own
    assert!(on(&c, Group::Works) && on(&c, Group::Web) && on(&c, Group::Data));
    set_on(&c, "online", false).unwrap();
    assert!(!on(&c, Group::Web) && on(&c, Group::Works));
    assert!(set_on(&c, "vault", true).is_err() && set_on(&c, "books", true).is_err());
    // before 2.2.2: a switch per skill, 「自动用」 beside it — that one is ignored; a 技能 is on while any of its was
    pref_set(&c, PREF, &json!({ "books": { "enabled": false, "auto": true }, "web": { "enabled": true, "auto": false }, "word": { "enabled": false, "auto": true }, "excel": { "enabled": false, "auto": true }, "pdf": { "enabled": false, "auto": false } })).unwrap();
    assert!(on(&c, Group::Web) && on(&c, Group::Works) && !on(&c, Group::Office) && !on(&c, Group::Pdf) && on(&c, Group::Text));
    set_on(&c, "pdf", true).unwrap();
    assert!(on(&c, Group::Pdf) && !on(&c, Group::Office));
    assert_eq!(contact(&c), None);
    set_contact(&c, " me@example.com ").unwrap();
    assert_eq!(contact(&c).as_deref(), Some("me@example.com"));
    assert!(set_contact(&c, "not a contact").is_err());
    set_contact(&c, "").unwrap();
    assert_eq!(contact(&c), None);
}

#[test]
fn results_are_numbered_web_sources() {
    let mut s = Sources::default();
    let pages = vec![web::Page { title: "台风「海燕」登陆".into(), url: "https://news.example.com/a".into(), content: "今天下午……".into() }];
    let a = web_results("台风", &pages, &mut s, 4000);
    assert!(a.text.contains("[1] 台风「海燕」登陆（news.example.com）：今天下午") && a.module.as_deref() == Some(data::WEB), "{}", a.text);
    let again = web_results("台风", &pages, &mut s, 4000);
    assert!(again.text.contains("[1] ")); // the same page keeps its number
    assert_eq!(s.0.len(), 1);
    let w = tauri::async_runtime::block_on(works::find(Which::Books, "三体", None, works::Reach::default(), true)).unwrap();
    let found = vec![("三体".to_string(), Ok(w)), ("没有这本".to_string(), Ok(None))];
    let a = works_results(Which::Books, &found, &mut s, 4000);
    assert!(a.text.contains("[2] 《三体》：原名 The Three-Body Problem；作者 刘慈欣；国家 中国；类型 虚构；2006 年") && a.text.contains("「没有这本」：没查到"), "{}", a.text);
    assert_eq!(a.label, "书单检索「三体」等 2 本 · 查到 1 个");
    assert_eq!(s.0[1].url.as_deref(), Some("https://openlibrary.org/works/OL17267881W"));
}

#[test]
fn tools_instructions_and_the_mock() {
    let all: Vec<&Skill> = SKILLS.iter().collect();
    let defs = tools(&all);
    // nine skills of one tool each, and the engine's tools (in tests the engine crates' own lists: PDF, web,
    // Word, txt, Excel 工具箱 and the deck tools; Excel's and Word's write tools give `items` since agent-engine 1.2.0, so they are on)
    let cat = enginekit::catalog();
    let engine = &cat.tools;
    assert!(engine.iter().filter(|(e, _)| e == "pdf").count() >= 7 && ["pdf", "web", "word", "txt", "excel", "ppt", "image", "audio"].iter().all(|k| engine.iter().any(|(e, _)| e == k)) && engine.iter().all(|(e, _)| ["pdf", "web", "word", "txt", "excel", "ppt", "image", "audio"].contains(&e.as_str())));
    assert!(cat.has("excel_read") && cat.has("excel_edit"));
    // (联网搜索 is the engine's web_tavily since 2.1.4; 书单 and 影单检索 share one tool, so do the 题库 SKILLs: five of
    // their own)
    assert_eq!(defs.len(), 5 + engine.len());
    // a shared tool's kind / category: only the skills it is offered with
    let works = |keys: &[&str]| definition(&keys.iter().filter_map(|k| skill(k)).collect::<Vec<_>>()).unwrap()["function"]["parameters"]["properties"]["kind"]["enum"].clone();
    assert_eq!((works(&[BOOKS, FILMS]), works(&[FILMS])), (json!(["book", "film"]), json!(["film"])));
    let qb = definition(&[skill(QBANK_GENERAL).unwrap()]).unwrap();
    assert_eq!(qb["function"]["parameters"]["properties"]["category"]["enum"], json!(["general"]));
    assert!(qb["function"]["parameters"]["properties"].get("job").is_none() && qb["function"]["parameters"]["properties"].get("materials").is_none(), "{qb}");
    assert!(definition(&[]).is_none());
    for (e, t) in engine {
        let key = match e.as_str() { "pdf" => PDF, "web" => WEB, "word" => WORD, "txt" => TEXT, "ppt" => SLIDES, "image" | "audio" => MEDIA, _ => EXCEL };
        assert!(is_tool(&t.name) && enginekit::skill_of(&t.name) == key && defs.iter().any(|d| d["function"]["name"] == t.name), "{e} {}: {}", t.name, enginekit::skill_of(&t.name));
    }
    assert!(defs.iter().any(|t| t["function"]["name"] == files::TOOL) && defs.iter().any(|t| t["function"]["name"] == KB_TOOL));
    // 读文件 / 查知识库 / 文本工具箱 only where the question has something for them; Word 和 Excel 工具箱 always
    // (it can also make a new document)
    let c = crate::youzi::store::tests::memory_db();
    let dir = crate::db::tests::temp_dir("skills-ctx");
    let p = crate::youzi::Youzi::init(&crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let keys = |ctx| offered(&c, p.env(), ctx).iter().map(|s| s.key).collect::<Vec<_>>();
    assert_eq!(keys(Ctx::default()), [BOOKS, FILMS, WEB, WORD, EXCEL, SEEKER, QBANK_RESUME, QBANK_GENERAL, QBANK_JOB]);
    assert_eq!(keys(Ctx { files: true, kb: true, text: true, pdf: true, tables: true, docs: true, slides: true }), [BOOKS, FILMS, WEB, FILES, KB, PDF, WORD, TEXT, EXCEL, SEEKER, QBANK_RESUME, QBANK_GENERAL, QBANK_JOB]);
    set_on(&c, "online", false).unwrap();
    assert!(!keys(Ctx::default()).contains(&WEB));
    set_on(&c, "online", true).unwrap();
    // without its Key: not outside the mock
    assert!(!offered(&c, Env { mode: crate::youzi::Mode::Real, ..p.env() }, Ctx::default()).iter().any(|s| s.key == WEB));
    let text = instructions(&all);
    assert!(text.contains("不带私人内容") && text.contains("题库（pomelo_qbank：category=resume 简历题、category=general 通用题、category=job 突击题）") && !text.contains("要求"), "{text}");
    assert!(instructions_with(&[], &|_| false, &|k| md::default(k).to_string()).is_empty());
    // the engine's tools are named only when the reply has them: all of them here (the built-in list)…
    assert!(text.contains("PDF 不用它，用 pdf_read 按页读\n") && text.contains("知识库里的 PDF 用 pdf_read") && text.contains("pdf_read 按页读") && text.contains("可以用 pdf_mathpix\n  - 先用 pdf_mathpix_quote"), "{text}");
    // …no Mathpix (no keys, or the dev app), no page images…
    let some = instructions_with(&all, &|n| ["pdf_read", "pdf_find", "pdf_info"].contains(&n), &|k| md::default(k).to_string());
    assert!(some.contains("- 能用的\n  - pdf_read 按页读，扫描页在本机识别\n  - pdf_find 按字找，繁简、跨行都找得到\n  - pdf_info 看页数和信息\n- 页码") && !some.contains("pdf_render") && !some.contains("pdf_outline") && !some.contains("mathpix"), "{some}");
    // …and no `engine` at all: nothing points at pdf_*, 读文件 / 查知识库 read the PDFs
    let none = instructions_with(&all, &|_| false, &|k| md::default(k).to_string());
    assert!(!none.contains("pdf_") && !none.contains("general-pdf-toolkit") && none.contains("general-file-reader（pomelo_file）") && none.contains("general-knowledge-base（pomelo_kb）"), "{none}");
    // a body I changed is what goes, under the program's name and when to use it
    let mine = instructions_with(&all, &|n| n == web::TOOL, &|k| if k == WEB { "只搜英文网站。".into() } else { md::default(k).into() });
    assert!(mine.contains(&format!("## general-web-search（web_tavily）\n{}\n只搜英文网站。", md::description(WEB))) && !mine.contains("第一次搜得不够") && mine.contains("- 找内容先用 search，问有哪些文件时用 files"), "{mine}");
    // 联网搜索 is named only when the reply has web_tavily
    assert!(!none.contains("general-web-search"), "{none}");
    assert_eq!(mock_calls("上网搜一下 台风路径")[0], (web::TOOL, json!({ "query": "台风路径" })));
    assert_eq!(mock_calls("查一下《三体》的作者")[0], (WORKS_TOOL, json!({ "kind": "book", "titles": ["三体"] })));
    assert_eq!(mock_calls("《霸王别姬》的导演是谁")[0].1["kind"], "film");
    assert_eq!(mock_calls("按柚子银行的 JD 出5道突击题")[0], (qbank::TOOL, json!({ "category": "job", "job": "柚子银行", "count": 5 })));
    // the call runs by its kind; an old name's call is the same (generate.rs turns it into today's first)
    let mut src = Sources::default();
    let a = tauri::async_runtime::block_on(run_with(true, works::Reach::default(), &mut src, WORKS_TOOL, r#"{"kind":"book","titles":["三体"]}"#, 4000));
    assert!(a.label.starts_with("书单检索「三体」"), "{}", a.label);
    let (name, args) = crate::youzi::tools::current_call("pomelo_find_film", r#"{"titles":["霸王别姬"]}"#).unwrap();
    let a = tauri::async_runtime::block_on(run_with(true, works::Reach::default(), &mut src, &name, &args, 4000));
    assert!(a.label.starts_with("影单检索「霸王别姬」"), "{}", a.label);
    assert_eq!(tauri::async_runtime::block_on(run_with(true, works::Reach::default(), &mut src, WORKS_TOOL, r#"{"titles":["三体"]}"#, 4000)).state, "failed");
    assert_eq!(mock_calls("在 合同.pdf 里找「押金」")[0], ("pdf_find", json!({ "file": "合同.pdf", "query": "押金" })));
    assert_eq!(mock_calls("读一下 合同.pdf 第 2 页")[0], ("pdf_read", json!({ "file": "合同.pdf", "pages": [2] })));
    assert_eq!(mock_calls("合同.pdf 有几页")[0].0, "pdf_info");
    assert!(mock_calls("你好").is_empty());
    // Excel 工具箱: what this reply has of it, the mock's calls (kept only when offered: data.rs)
    assert!(text.contains("general-excel-toolkit（excel_*）") && text.contains("excel_outline 看结构") && text.contains("- 改表格用 excel_edit、excel_format") && text.contains("- 出新的表格用 excel_create") && !text.contains("这次只能读"), "{text}");
    let reading = instructions_with(&all, &|n| ["excel_outline", "excel_read", "excel_find"].contains(&n), &|k| md::default(k).to_string());
    assert!(reading.contains("这次只能读"), "{reading}");
    let writing = instructions_with(&all, &|n| ["excel_read", "excel_edit", "excel_create"].contains(&n), &|k| md::default(k).to_string());
    assert!(writing.contains("- 改表格用 excel_edit\n- 出新的表格用 excel_create") && !writing.contains("excel_calc"), "{writing}");
    assert!(!none.contains("excel_"), "{none}");
    assert_eq!(mock_calls("把 预算.xlsx 的 B3 改成 3200")[0], ("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "cell": "B3", "value": "3200" }] })));
    assert_eq!(mock_calls("预算.xlsx 里最贵的是哪项")[0], ("excel_read", json!({ "file": "预算.xlsx" })));
    assert_eq!(mock_calls("把这些存成 Excel")[0].0, "excel_create");
    // Word 工具箱: the built-in list has it; no `engine` at all, no line…
    assert!(text.contains("general-word-toolkit") && !none.contains("word_"), "{text}");
    // …and a reply with only some of its tools has just those
    let word = instructions_with(&all, &|n| ["word_outline", "word_read", "word_edit", "word_create"].contains(&n), &|k| md::default(k).to_string());
    assert!(word.contains("general-word-toolkit（word_*）") && word.contains("word_outline 看结构") && word.contains("- 改 Word 用 word_edit\n- 出新的 Word 用 word_create") && !word.contains("word_find") && word.contains("署名「柚子」") && !word.contains("word_pages"), "{word}");
    let word = instructions_with(&all, &|n| ["word_format", "word_style", "word_math_edit", "word_clean", "word_compare", "word_note", "word_ref"].contains(&n), &|k| md::default(k).to_string());
    assert!(word.contains("- 改 Word 用 word_format、word_style、word_math_edit、word_clean、word_note、word_ref\n- 出新的 Word 用 word_compare"), "{word}");
    let new_only = instructions_with(&all, &|n| n == "word_create", &|k| md::default(k).to_string());
    assert!(new_only.contains("这次没有 Word 可读，只能用 word_create 新建") && !new_only.contains("file 写"), "{new_only}");
    assert_eq!(mock_calls("把这些存成 Word")[0].0, "word_create");
    // the mock model edits a PDF, a text file, compares two documents
    assert_eq!(mock_calls("把 合同.pdf 的标题改成 租房合同")[0], ("pdf_edit", json!({ "file": "合同.pdf", "info": { "title": "租房合同" } })));
    assert_eq!(mock_calls("把 合同.pdf 第 2 页拆出来")[0], ("pdf_split", json!({ "file": "合同.pdf", "pages": [2] })));
    assert_eq!(mock_calls("把 会议.m4a 转成文字")[0], ("audio_transcribe", json!({ "file": "会议.m4a" })));
    assert_eq!(mock_calls("把 照片.heic 转成 PNG")[0], ("image_prep", json!({ "file": "照片.heic", "format": "png" })));
    // attached pictures and recordings: a line each with what this reply has of them
    let media = instructions_with(&all, &|n| ["image_ocr", "image_prep", "audio_info", "audio_transcribe"].contains(&n), &|k| md::default(k).to_string());
    assert!(media.contains("## 图片（image_*）\n- 能用的\n  - image_ocr 在本机取图里的字\n- 出新文件用 image_prep，原件不动") && media.contains("- 文件工具的 file 写附件的文件名") && media.contains("（audio_*）\n- 能用的\n  - audio_info") && !media.contains("audio_prep") && !none.contains("image_"), "{media}");
    assert_eq!(mock_calls("把 周报.md 里「知识库」改成 搜索")[0], ("txt_edit", json!({ "file": "周报.md", "edits": [{ "old": "知识库", "new": "搜索" }] })));
    assert_eq!(mock_calls("周报.md 写了什么")[0].0, "txt_read");
    assert_eq!(mock_calls("对比 旧稿.docx 和 新稿.docx")[0], ("word_compare", json!({ "old": "旧稿.docx", "new": "新稿.docx" })));
    assert_eq!(mock_calls("把这些存成 Word，存到「/tmp/报告」")[0].1["folder"], "/tmp/报告");
    assert_eq!(mock_calls("把 简历.docx 第 2 段改成 三年产品经验。")[0], ("word_edit", json!({ "file": "简历.docx", "edits": [{ "para": 2, "starts_with": "", "text": "三年产品经验" }] })));
    assert_eq!(mock_calls("把 简历.docx 第 2 段「第一段」改成 编的\n\n附件的字")[0], ("word_edit", json!({ "file": "简历.docx", "edits": [{ "para": 2, "starts_with": "第一段", "text": "编的" }] })));
    assert_eq!(mock_calls("简历.docx 写得怎么样")[0], ("word_read", json!({ "file": "简历.docx" })));
}

/// How files are changed is said once, whatever toolboxes this reply has, and only when it has a tool that writes one.
#[test]
fn changing_files_is_said_once() {
    let all: Vec<&Skill> = SKILLS.iter().collect();
    let text = instructions(&all);
    for once in ["一键撤销", "受保护的地方", "只在回答里写", "新文件默认存到桌面", "check_only", "这次调用里的改动都不做", "列出的路径"] {
        assert_eq!(text.matches(once).count(), 1, "{once}: {text}");
    }
    assert!(text.contains("pdf_redact 每次都这样"), "{text}");
    let rules = |names: &[&str]| file_rules(&|n| names.contains(&n), false);
    assert_eq!(rules(&["pdf_read", "excel_read", "image_ocr"]), "");
    // a file changed in place: nothing about new ones; no tool named that isn't here
    let edits = rules(&["txt_edit"]);
    assert!(edits.starts_with("【改文件】") && edits.contains("确认卡片") && edits.contains("check_only") && !edits.contains("桌面") && !edits.contains("pdf_redact"), "{edits}");
    // only new ones
    let makes = rules(&["excel_create", "image_prep"]);
    assert!(makes.contains("桌面") && makes.contains("一键撤销") && !makes.contains("受保护") && !makes.contains("check_only"), "{makes}");
    // the 知识库's paths only with it
    let no_kb = instructions_with(&all.iter().copied().filter(|s| s.key != KB).collect::<Vec<_>>(), &|n| n == "txt_read", &|k| md::default(k).to_string());
    assert!(no_kb.contains("file 写附件的文件名\n") && !no_kb.contains(KB_TOOL), "{no_kb}");
}
