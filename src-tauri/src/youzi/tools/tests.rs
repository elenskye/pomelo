//! What each kind of reply is offered, word for word (snapshots/): the tools' JSON and the three parts of the system
//! message. Taken from 1.3's code before the tools went into one list (2.0 P1); a change shows as a diff here.
//!   POMELO_SNAPSHOT_WRITE=1 cargo test tools::tests   (writes them anew)

use super::*;
use crate::youzi::cloud::KeyStore;
use crate::youzi::data::tests::{seed_finance, seed_jobs, TODAY};
use crate::youzi::Mode;
use std::path::PathBuf;

fn pomelo() -> Connection {
    let c = crate::db::tests::memory_db();
    seed_jobs(&c);
    seed_finance(&c);
    for (t, name) in [("list", "想去的地方"), ("progress", "钢琴课")] {
        crate::modules::custom::create(&c, serde_json::from_value(serde_json::json!({ "template": t, "name": name })).unwrap()).unwrap();
    }
    c
}

fn access(c: &Connection, cloud: bool, hidden: &[&str]) -> data::Access {
    let made = data::made(c);
    let mut allowed: Vec<String> = data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect();
    allowed.extend([data::FIN_FLOW.to_string(), janitor::MODULE.to_string(), data::SEEKER.to_string()]);
    allowed.extend(made.iter().map(|m| m.key.clone()));
    data::Access { hidden: hidden.iter().map(|s| s.to_string()).collect(), cloud, cloud_allowed: allowed, made }
}

struct Case {
    name: &'static str,
    cloud: bool,
    hidden: &'static [&'static str],
    scene: Scene,
    situation: Situation,
    mode: Mode,
    keys: &'static [&'static str],
    /// A skill of mine saved (on, automatic), ticking tools by their names before 2.1.4.
    mine: bool,
}

fn ctx(files: bool, kb: bool, text: bool, pdf: bool) -> skills::Ctx {
    skills::Ctx { files, kb, text, pdf, tables: false, docs: false, slides: kb }
}

fn cases() -> Vec<Case> {
    let plain = |name, cloud, scene| Case { name, cloud, hidden: &[], scene, situation: Situation::default(), mode: Mode::Mock, keys: &[], mine: false };
    vec![
        plain("chat_cloud", true, Scene::Chat),
        Case { hidden: &["finance", "books", "rater", "seeker", "janitor", "list/1"], ..plain("chat_hidden", true, Scene::Chat) },
        Case { hidden: &["todo", "books", "films", "games", "drawing", "packing", "finance", "jobs", "notes", "articles", "days", "bookmarks", "list/1", "progress/2", "janitor", "rater", "seeker"], ..plain("chat_all_hidden", true, Scene::Chat) },
        Case { situation: Situation::default(), ..plain("scheduled", true, Scene::Scheduled) },
        Case { situation: Situation { ctx: ctx(true, false, true, true), attachment_engines: vec!["txt".into(), "pdf".into()], ..Default::default() }, ..plain("chat_files", true, Scene::Chat) },
        // a Word document attached: Word 工具箱's reads preloaded, rest deferred
        Case { situation: Situation { ctx: skills::Ctx { docs: true, ..ctx(true, false, false, false) }, attachment_engines: vec!["word".into()], ..Default::default() }, ..plain("chat_docs", true, Scene::Chat) },
        // a skill of mine ticking 翻旧对话 and 书单检索 by their old names: today's tools (书单检索 brings 影单检索 along)
        Case { mine: true, ..plain("chat_mine", true, Scene::Chat) },
        // Pub2MD's own (its search loop: pub2md/search.rs; the 手册 lists them)
        plain("pub2md", true, Scene::Pub2md),
        // a table attached: Excel 工具箱's reads preloaded (mock mode: nothing that borrows Excel)
        Case { situation: Situation { ctx: skills::Ctx { tables: true, ..ctx(true, false, false, false) }, attachment_engines: vec!["excel".into()], ..Default::default() }, ..plain("chat_tables", true, Scene::Chat) },
        // a deck attached: the engine's ppt_read and ppt_find preloaded with the files skill
        Case { situation: Situation { ctx: ctx(true, false, false, false), attachment_engines: vec!["ppt".into()], ..Default::default() }, ..plain("chat_slides", true, Scene::Chat) },
        // a picture attached, a recording attached: the engine's image_* and audio_* with the files skill
        Case { situation: Situation { ctx: ctx(true, false, false, false), attachment_engines: vec!["image".into()], ..Default::default() }, ..plain("chat_images", true, Scene::Chat) },
        Case { situation: Situation { ctx: ctx(true, false, false, false), attachment_engines: vec!["audio".into()], ..Default::default() }, ..plain("chat_audio", true, Scene::Chat) },
        Case { situation: Situation { ctx: ctx(false, true, true, true), ..Default::default() }, ..plain("chat_kb", true, Scene::Chat) },
        Case { situation: Situation { memo_groups: Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec()), ..Default::default() }, ..plain("chat_main", true, Scene::Chat) },
        // 右侧小窗 TEMP on a module page: core resident + page's read/write preloaded + rest in directory
        Case { situation: Situation { temp: true, page: Some("todo".into()), ..Default::default() }, ..plain("chat_temp", true, Scene::Chat) },
        // 子对话 (2.0 P6): nothing ticked (查知识库 only, with a 知识库); some groups and 写记忆
        Case { situation: Situation { ctx: ctx(false, true, false, false), ticked: Some(Ticked::default()), ..Default::default() }, ..plain("side_bare", true, Scene::Chat) },
        Case {
            situation: Situation { ticked: Some(vec![Group::Data, Group::Web, Group::Ask].into()), memo_groups: Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec()), ..Default::default() },
            ..plain("side_some", true, Scene::Chat)
        },
        plain("record", true, Scene::Record),
        // Worker (2.0 P7): its files, reading like a 定时任务 (no one to ask)
        Case { situation: Situation { ctx: skills::Ctx { tables: true, ..ctx(true, false, true, true) }, attachment_engines: vec!["txt".into(), "pdf".into(), "excel".into()], ..Default::default() }, ..plain("worker", true, Scene::Worker) },
        plain("janitor_cloud", true, Scene::Janitor),
        Case { situation: Situation { unattended: true, ..Default::default() }, ..plain("janitor_unattended", true, Scene::Janitor) },
        Case { situation: Situation { ctx: ctx(true, true, false, true), attachment_engines: vec!["pdf".into()], ..Default::default() }, mode: Mode::Real, ..plain("real_no_keys", true, Scene::Chat) },
        Case {
            situation: Situation { ctx: skills::Ctx { tables: true, ..ctx(true, true, false, true) }, attachment_engines: vec!["pdf".into(), "excel".into()], ..Default::default() },
            mode: Mode::Real,
            keys: &[skills::web::ACCOUNT, skills::enginekit::ID_ACCOUNT, skills::enginekit::KEY_ACCOUNT],
            ..plain("real_keys", true, Scene::Chat)
        },
    ]
}

fn render(case: &Case, pomelo: &Connection, youzi: &Connection) -> String {
    let keys = KeyStore::memory();
    for k in case.keys {
        keys.save(k, "test").unwrap();
    }
    let env = Env { mode: case.mode, keys: &keys };
    let access = access(pomelo, case.cloud, case.hidden);
    let Some(mut plan) = offer(youzi, env, &access, case.scene, &case.situation) else { return "(nothing offered)\n".into() };
    with_writing(&mut plan, pomelo, &access, TODAY, case.scene);
    let names: Vec<_> = plan.tools.iter().chain(&plan.deferred).map(load::name).collect();
    let data_part = if plan.own { String::new() } else { data::instructions(TODAY, &access, &names) };
    match case.name {
        "real_no_keys" | "worker" => assert!(!plan.skilled.contains("pdf_mathpix")),
        "side_bare" => assert!(plan.skilled.contains("PDF 也用 pomelo_kb") && !plan.skilled.contains("pdf_")),
        "chat_all_hidden" => assert!(!data_part.contains(cite::SEARCH) && !data_part.contains(cite::READ) && !plan.tools.iter().any(|t| t["function"]["description"].as_str().is_some_and(|d| d.contains(cite::READ)))),
        _ => {}
    }
    let dir_defs: Vec<Value> = plan.deferred.iter().filter(|d| !matches!(load::name(d), skills::KB_TOOL | skills::files::TOOL | mine::TOOL)).cloned().collect();
    let dir_part = if dir_defs.is_empty() { String::new() } else { format!("== 目录\n{}\n", load::directory(&dir_defs)) };
    format!(
        "== tools\n{}\n{dir_part}== 查数据\n{}\n== 记数据\n{}\n== 技能\n{}\n== reads_files {} · verify {} · own {}\n",
        serde_json::to_string_pretty(&plan.tools).unwrap(),
        data_part,
        plan.writing,
        plan.skilled,
        plan.reads_files,
        names.contains(&skills::WORKS_TOOL),
        plan.own
    )
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/youzi/tools/snapshots")
}

#[test]
fn offers_as_before() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let with_mine = crate::youzi::store::tests::memory_db();
    let id = mine::save(&with_mine, None, "---\nname: digest\ndescription: 回顾旧对话、核对书时用 talk_recall 和 pomelo_find_book\n---\n\n先 talk_recall，再 pomelo_find_book。", &["talk_recall".into(), "pomelo_find_book".into()]).unwrap();
    mine::set(&with_mine, id, true).unwrap();
    let write = std::env::var_os("POMELO_SNAPSHOT_WRITE").is_some();
    let mut differ = vec![];
    for case in cases() {
        let got = render(&case, &pomelo, if case.mine { &with_mine } else { &youzi });
        let path = dir().join(format!("{}.txt", case.name));
        if write {
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("没有快照 {}（POMELO_SNAPSHOT_WRITE=1 先写）", path.display()));
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
            differ.push(format!("{}: 第 {} 行起不一样\n  现在：{}\n  快照：{}", case.name, line + 1, got.lines().nth(line).unwrap_or(""), want.lines().nth(line).unwrap_or("")));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// One snapshot per case, none left over from a case that is gone (or renamed).
#[test]
fn snapshots_are_the_cases() {
    let mut files: Vec<String> = std::fs::read_dir(dir()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    let mut want: Vec<String> = cases().iter().map(|c| format!("{}.txt", c.name)).collect();
    files.sort();
    want.sort();
    assert_eq!(files, want);
}

/// In the mock's window a chat keeps its tools: the definitions and the room kept for results
/// (chat.rs `Lookup::kept`), then the instructions, a question and room for the reply (`context::select`).
#[test]
fn the_chat_tool_set_fits_the_mock_window() {
    use crate::youzi::context::{estimate, reserve, MOCK_WINDOW};
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    for case in cases().into_iter().filter(|c| c.scene == Scene::Chat && c.mode == Mode::Mock) {
        let keys = KeyStore::memory();
        let env = Env { mode: case.mode, keys: &keys };
        let access = access(&pomelo, case.cloud, case.hidden);
        let mut plan = offer(&youzi, env, &access, case.scene, &case.situation).unwrap();
        with_writing(&mut plan, &pomelo, &access, TODAY, case.scene);
        let kept = estimate(&serde_json::to_string(&plan.tools).unwrap()) + 64 + reserve(MOCK_WINDOW);
        let left = MOCK_WINDOW - kept;
        let base = estimate(&[data::instructions(TODAY, &access, &plan.tools.iter().chain(&plan.deferred).map(load::name).collect::<Vec<_>>()), plan.writing.clone(), plan.skilled.clone()].concat()) + 1000;
        assert!(base + reserve(left) <= left, "{}：工具 {kept}，说明 {base}，放不进 {MOCK_WINDOW}", case.name);
        // the recent text's budget keeps room for them (context.rs `raw_budget`)
        let tools_and_rules = kept - reserve(MOCK_WINDOW) + base - 1000;
        assert!(tools_and_rules <= crate::youzi::context::TOOLS_ROOM, "{}：工具和说明 {tools_and_rules} 超过 TOOLS_ROOM", case.name);
    }
}

#[test]
fn main_tool_budget() {
    use crate::youzi::context::estimate;
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let acc = access(&pomelo, true, &[]);
    let memo = Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec());

    // 1. Main conversation base (no attachments, no KB, includes pomelo_tools + its directory)
    let base_plan = offer(&youzi, env, &acc, Scene::Chat, &Situation { memo_groups: memo.clone(), ..Default::default() }).unwrap();
    let base_count = base_plan.tools.len();
    let base_tokens = estimate(&serde_json::to_string(&base_plan.tools).unwrap());
    eprintln!("main_base: {base_count} tools, {base_tokens} tokens");
    assert!(base_count <= 33, "main_base count {base_count} > 33");
    assert!(base_tokens <= 9000, "main_base tokens {base_tokens} > 9000");

    // 2. Main conversation + all 4 attachment kinds (3 reads preloaded each + pomelo_file = base + 13)
    let att_sit = Situation {
        memo_groups: memo.clone(),
        ctx: skills::Ctx { files: true, kb: false, text: true, pdf: true, tables: true, docs: true, slides: false },
        attachment_engines: vec!["pdf".into(), "word".into(), "excel".into(), "txt".into()],
        ..Default::default()
    };
    let att_plan = offer(&youzi, env, &acc, Scene::Chat, &att_sit).unwrap();
    let att_count = att_plan.tools.len();
    let att_tokens = estimate(&serde_json::to_string(&att_plan.tools).unwrap());
    let base_loader = estimate(&base_plan.tools.iter().find(|t| load::name(t) == load::TOOL).unwrap().to_string());
    let att_loader = estimate(&att_plan.tools.iter().find(|t| load::name(t) == load::TOOL).unwrap().to_string());
    eprintln!("main_4_attachments: {att_count} tools (+{}), {att_tokens} tokens (+{}), loader {base_loader} -> {att_loader} (+{})", att_count - base_count, att_tokens - base_tokens, att_loader - base_loader);
    for t in &att_plan.tools {
        let n = load::name(t);
        if !base_plan.tools.iter().any(|b| load::name(b) == n) {
            eprintln!("  added {n}: {} tokens", estimate(&t.to_string()));
        }
    }
    assert!(att_count <= base_count + 13, "main_4_attachments count {att_count} > base({base_count}) + 13");
    // 13 preloaded tools = 4786 tokens (engine 1.7.2: `stamp` on the reads that go on); pomelo_tools directory grows +1128 for all 4 engine toolboxes (+5753 total vs +4600 target).
    let att_added_tools: i64 = att_plan.tools.iter().filter(|t| !base_plan.tools.iter().any(|b| load::name(b) == load::name(t))).map(|t| estimate(&t.to_string())).sum();
    eprintln!("  sum of 13 added tools alone: {att_added_tools} tokens (directory growth: +{})", att_loader - base_loader);
    assert!(att_added_tools <= 4850, "13 added tools {att_added_tools} > 4850");
    assert!(att_tokens <= base_tokens + 5950, "main_4_attachments tokens {att_tokens} > base({base_tokens}) + 5950");

    // a picture's and a recording's: the reads preloaded, the rest in the directory; no single one over its budget
    for engine in ["image", "audio"] {
        let p = offer(&youzi, env, &acc, Scene::Chat, &Situation { memo_groups: memo.clone(), ctx: skills::Ctx { files: true, ..ctx(true, false, false, false) }, attachment_engines: vec![engine.into()], ..Default::default() }).unwrap();
        let added: Vec<(String, i64)> = p.tools.iter().filter(|t| load::name(t).starts_with(&format!("{engine}_"))).map(|t| (load::name(t).to_string(), estimate(&t.to_string()))).collect();
        eprintln!("{engine}: preloaded {added:?}");
        assert!(added.len() <= 4 && added.iter().map(|a| a.1).sum::<i64>() <= 1500 && added.iter().all(|a| a.1 <= 500), "{added:?}");
        assert!(p.deferred.iter().filter(|t| load::name(t).starts_with(&format!("{engine}_"))).all(|t| estimate(&t.to_string()) <= 1000));
        assert!(p.deferred.iter().chain(&p.tools).any(|t| load::name(t) == format!("{engine}_prep")));
    }

    // 3. TEMP window on a module page (resident + page's read/write preloaded)
    for page in ["todo", "finance", "articles", "books"] {
        let temp_plan = offer(&youzi, env, &acc, Scene::Chat, &Situation { temp: true, page: Some(page.into()), ..Default::default() }).unwrap();
        let tc = temp_plan.tools.len();
        let tt = estimate(&serde_json::to_string(&temp_plan.tools).unwrap());
        eprintln!("temp({page}): {tc} tools, {tt} tokens");
        assert!(tc <= 15, "temp({page}) count {tc} > 15");
        assert!(tt <= 5000, "temp({page}) tokens {tt} > 5000");
    }

    // 4. Full main conversation after loading every deferred tool (baseline)
    let real_keys = KeyStore::memory();
    for k in [skills::web::ACCOUNT, skills::enginekit::ID_ACCOUNT, skills::enginekit::KEY_ACCOUNT] {
        real_keys.save(k, "test").unwrap();
    }
    let full_ctx = skills::Ctx { files: true, kb: true, text: true, pdf: true, tables: true, docs: true, slides: true };
    let full_sit = Situation {
        memo_groups: memo.clone(),
        ctx: full_ctx,
        attachment_engines: vec!["pdf".into(), "word".into(), "excel".into(), "txt".into()],
        ..Default::default()
    };
    let real_env = Env { mode: Mode::Real, keys: &real_keys };
    let before_full = offer(&youzi, real_env, &acc, Scene::Chat, &full_sit).unwrap();
    let all_names: Vec<String> = before_full.deferred.iter().map(|d| load::name(d).to_string()).collect();
    let loaded_sit = Situation { loaded: load::Loaded { names: all_names, ..Default::default() }, ..full_sit };
    let full_plan = offer(&youzi, real_env, &acc, Scene::Chat, &loaded_sit).unwrap();
    let full_count = full_plan.tools.len();
    let full_tokens = estimate(&serde_json::to_string(&full_plan.tools).unwrap());
    eprintln!("main_full_loaded(real): {full_count} tools, {full_tokens} tokens");

    // Also report side_some and scheduled for visibility
    let side_plan = offer(&youzi, env, &acc, Scene::Chat, &Situation { ticked: Some(vec![Group::Data, Group::Web, Group::Ask].into()), memo_groups: memo.clone(), ..Default::default() }).unwrap();
    eprintln!("side_some: {} tools, {} tokens", side_plan.tools.len(), estimate(&serde_json::to_string(&side_plan.tools).unwrap()));
    let sched_plan = offer(&youzi, env, &acc, Scene::Scheduled, &Situation::default()).unwrap();
    eprintln!("scheduled: {} tools, {} tokens", sched_plan.tools.len(), estimate(&serde_json::to_string(&sched_plan.tools).unwrap()));

    // Per-tool single-item budgets and exemption lists (may only shrink, never grow)
    const RESIDENT_EXEMPT: &[&str] = &["excel_read"];
    const DEFERRED_EXEMPT: &[&str] = &["pdf_edit", "excel_format", "excel_chart", "excel_table", "excel_edit", "word_ref", "word_table"];
    for t in &att_plan.tools {
        let name = load::name(t);
        if name == load::TOOL {
            continue;
        }
        let cost = estimate(&t.to_string());
        // one tool for 任务, 目标 and 分组, the same Muse has (2.2.7); the total above still holds
        if cost > if name == "pomelo_write_task" { 750 } else { 500 } {
            assert!(RESIDENT_EXEMPT.contains(&name), "resident/preloaded {name}: {cost} > 500");
        }
    }
    let mut over_deferred: Vec<&str> = vec![];
    for t in &full_plan.deferred {
        let name = load::name(t);
        let cost = estimate(&t.to_string());
        if cost > 1000 {
            assert!(DEFERRED_EXEMPT.contains(&name), "deferred {name}: {cost} > 1000");
            over_deferred.push(name);
        }
    }
    eprintln!("deferred_over_1000: {over_deferred:?}");
    // Every Pomelo on-demand summary <= 30 chars
    for sp in SPECS {
        if let Some(s) = load::summary_of(sp.name) {
            assert!(!s.is_empty() && s.chars().count() <= 30, "{} summary too long: {s}", sp.name);
        }
    }
}

#[test]
fn entries_hold_together() {
    use std::collections::HashSet;
    // one entry per name; every skill reaches some scene
    let names: HashSet<&str> = SPECS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), SPECS.len());
    assert!(skills::SKILLS.iter().all(|sk| !skill_scenes(sk.key).is_empty()));
    assert!(skills::SKILLS.iter().filter(|sk| ![skills::PDF, skills::EXCEL, skills::WORD, skills::TEXT, skills::WEB].contains(&sk.key)).all(|sk| spec_of(sk.tool).is_some_and(|s| s.skills.contains(&sk.key))));
    // 联网搜索 is the engine's: no entry of its own
    assert!(spec_of(skills::web::TOOL).is_none() && spec_of(skills::web::OLD_TOOL).is_none());
    // the skills that propose: the 题库 SKILLs; the file toolboxes change files themselves (all the engine's: below)
    let proposing: Vec<&str> = SPECS.iter().filter(|s| s.effect == Effect::Propose).flat_map(|s| s.skills.iter().copied()).collect();
    assert_eq!(proposing, [skills::QBANK_RESUME, skills::QBANK_GENERAL, skills::QBANK_JOB]);
    assert!(SPECS.iter().all(|s| s.effect != Effect::Direct));
    // the engine's: reads, and the write tools that change the file at the reply's end
    assert_eq!(effect("excel_read"), Some(Effect::Read));
    for t in ["excel_edit", "word_edit", "txt_edit", "pdf_edit"] {
        assert_eq!(effect(t), enginekit::known().has(t).then_some(Effect::Direct), "{t}");
    }
    // a 定时任务 writes no Pomelo data: only reads (and the engine's file toolboxes: their cards wait in the conversation)
    assert!(SPECS.iter().filter(|s| s.scenes.contains(&Scene::Scheduled)).all(|s| s.effect == Effect::Read));
    assert!(skill_scenes(skills::TEXT).contains(&Scene::Scheduled) && !skill_scenes(skills::PDF).contains(&Scene::Scheduled));
    // dispatch: by entry, the engine's by its list, nothing else
    assert_eq!(handler("pomelo_todo"), Some(Handler::Data));
    assert_eq!(handler("pdf_read"), Some(Handler::Engine));
    assert_eq!(handler("pomelo_janitor_backup_trash"), None);
    // the 手册 lists every entry and the engine's tools, each with what it is and its parameters
    let cat = skills::enginekit::catalog();
    let listed = handbook(&cat);
    assert_eq!(listed.len(), SPECS.len() + cat.tools.len());
    assert!(listed.iter().all(|t| !t.description.is_empty() && !t.who.is_empty()));
    let todo = listed.iter().find(|t| t.name == "pomelo_todo").unwrap();
    assert_eq!((todo.group, todo.gate, todo.effect), ("查数据", Some("一步一步"), Effect::Read));
    assert!(todo.params.iter().any(|p| p.name == "view" && p.required && p.kind.starts_with("string：")));
    let pdf = listed.iter().find(|t| t.name == "pdf_read").unwrap();
    assert_eq!((pdf.skill.as_deref(), pdf.who.as_slice()), (Some("PDF 工具箱"), ["对话", "复盘记录", "Worker"].as_slice()));
    // an engine tool's name in Chinese is the engine's own short name
    assert_eq!(pdf.label, cat.tools.iter().find(|t| t.1.name == "pdf_read").unwrap().1.title);
    // a merged tool: its skills, its fields per action
    let qbank = listed.iter().find(|t| t.name == skills::qbank::TOOL).unwrap();
    assert_eq!(qbank.skill.as_deref(), Some("简历题 · 通用题 · 突击题"));
}

#[test]
fn every_tool_that_does_something_lists_what_it_needs() {
    let cat = skills::enginekit::catalog();
    let listed = handbook(&cat);
    for s in SPECS.iter().filter(|s| s.effect != Effect::Read) {
        // each field is a parameter of its definition (`a|b`: each of them); one with no parameters needs none
        let t = listed.iter().find(|t| t.name == s.name).unwrap();
        assert!(!s.fields.is_empty() || t.params.is_empty(), "{} has no field list", s.name);
        for f in s.fields {
            for k in f.name.split('|') {
                assert!(t.params.iter().any(|p| p.name == k), "{}: no parameter {k}", s.name);
            }
        }
        if s.handler == Handler::Act {
            for p in &t.params {
                assert!(p.name == "replace" || s.fields.iter().any(|f| f.name.split('|').any(|k| k == p.name)), "{}: unlisted parameter {}", s.name, p.name);
            }
        }
        assert_eq!(t.fields.len(), s.fields.len());
    }
    assert!(SPECS.iter().filter(|s| s.effect == Effect::Read).all(|s| s.fields.is_empty()));
}

#[test]
fn a_call_missing_what_it_needs_is_told_to_ask() {
    let sched = own::SCHEDULE;
    let full = r#"{"action":"add","name":"下周计划","every":"week","day":7,"at":"20:00","prompt":"提醒我做下周计划"}"#;
    assert_eq!(missing(sched, full, true), None);
    let no_time = r#"{"action":"add","name":"下周计划","every":"week","day":7,"at":" ","prompt":"提醒我做下周计划"}"#;
    let told = missing(sched, no_time, true).unwrap();
    assert!(told.starts_with("缺：几点\n") && told.contains(ask::TOOL) && told.contains("不要自己编"), "{told}");
    // no 问我 (a model or a task that can't ask): in the reply
    let told = missing(sched, r#"{"action":"add","every":"day"}"#, false).unwrap();
    assert!(told.starts_with("缺：名称、几点、到点做什么\n") && told.contains("在回复里直接问对方") && !told.contains(ask::TOOL), "{told}");
    // any of a|b will do; reads, unknown tools and bad JSON aren't this check's
    assert_eq!(missing("pomelo_write_entry", r#"{"action":"edit","on":"2026-11-02","amount":30}"#, true), None);
    assert!(missing("pomelo_write_entry", r#"{"action":"edit","amount":30}"#, true).unwrap().starts_with("缺：哪一笔"));
    assert!(missing(act::kb::TOOL, r#"{"library":"工作"}"#, true).is_some());
    assert_eq!(missing("pomelo_todo", "{}", true), None);
    assert_eq!(missing(sched, "不是 JSON", true), None);
    // every week / month / year without its day is missing it too (not a failed check)
    for every in ["week", "month", "year"] {
        let told = missing(sched, &format!(r#"{{"action":"add","name":"下周计划","every":"{every}","at":"20:00","prompt":"提醒我"}}"#), true).unwrap();
        assert!(told.starts_with("缺：哪天\n") && told.contains(ask::TOOL), "{told}");
    }
    assert!(missing(sched, r#"{"action":"add","every":"week"}"#, false).unwrap().starts_with("缺：名称、几点、到点做什么、哪天\n"));
    assert_eq!(missing(sched, r#"{"action":"add","name":"喝水","every":"day","at":"08:00","prompt":"提醒我喝水"}"#, true), None);
    // a merged tool: what it does first, then only what that action needs (each action's own list)
    assert!(missing(sched, "{}", true).unwrap().starts_with("缺：做什么\n"));
    assert_eq!(missing(sched, r#"{"action":"list"}"#, true), None);
    assert!(missing(sched, r#"{"action":"edit"}"#, true).unwrap().starts_with("缺：哪个定时任务\n"));
    assert!(missing(sched, r#"{"action":"delete"}"#, true).unwrap().starts_with("缺：哪个定时任务\n"));
    assert_eq!(missing(sched, r#"{"action":"edit","id":3,"enabled":false}"#, true), None);
    let memo = super::super::memory::TOOL;
    for (args, first) in [(r#"{"action":"add","content":"x"}"#, "缺：哪个组\n"), (r#"{"action":"edit"}"#, "缺：哪一条\n"), (r#"{"action":"merge","content":"x"}"#, "缺：哪几条\n"), (r#"{"action":"move","id":1}"#, "缺：常驻还是档案\n"), (r#"{"action":"delete"}"#, "缺：哪一条\n")] {
        assert!(missing(memo, args, true).unwrap().starts_with(first), "{args}");
    }
    for args in [r#"{"action":"find","query":"x"}"#, r#"{"action":"tidy"}"#, r#"{"action":"edit","id":2}"#] {
        assert_eq!(missing(memo, args, true), None, "{args}");
    }
    assert!(missing(skills::qbank::TOOL, r#"{"count":3}"#, true).unwrap().starts_with("缺：哪类题\n"));
    assert_eq!(missing(skills::qbank::TOOL, r#"{"category":"job"}"#, true), None);
    // 开子对话: a template's name will do for its name
    assert_eq!(missing(act::side::TOOL, r#"{"template":"雅思考官"}"#, true), None);
    assert!(missing(act::side::TOOL, r#"{"prompt":"陪我练口语"}"#, true).unwrap().starts_with("缺：名字"));
}

/// Who gets 问我, 委派 and the PDF 工具箱 by where the reply is (the review of 2.0).
#[test]
fn ask_delegate_and_pdf_go_where_they_can_be_used() {
    use crate::youzi::chat::{offers_pdf, unattended};
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let names = |s: &Situation, scene: Scene| offer(&youzi, env, &access, scene, s).map(|p| p.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
    let has = |s: &Situation, scene: Scene, tool: &str| names(s, scene).iter().any(|t| t == tool);
    // a 子对话 asks when it ticked 问我 (a cloud model)
    assert!(has(&Situation { ticked: Some(vec![Group::Ask].into()), ..Default::default() }, Scene::Chat, ask::TOOL));
    assert!(!has(&Situation { ticked: Some(vec![Group::Web].into()), ..Default::default() }, Scene::Chat, ask::TOOL));
    let local = super::data::Access { cloud: false, ..access.clone() };
    assert!(!offer(&youzi, env, &local, Scene::Chat, &Situation { ticked: Some(vec![Group::Ask].into()), ..Default::default() }).is_some_and(|p| p.tools.iter().any(|t| t["function"]["name"] == ask::TOOL)));
    // the main conversation delegates; a 临时会话 doesn't
    assert!(has(&Situation::default(), Scene::Chat, super::super::delegate::TOOL));
    assert!(!has(&Situation { temp: true, ..Default::default() }, Scene::Chat, super::super::delegate::TOOL));
    // a delegated DevJanitor has nobody to answer
    assert!(has(&Situation { unattended: unattended("看看磁盘", false), ..Default::default() }, Scene::Janitor, ask::TOOL));
    assert!(!has(&Situation { unattended: unattended("看看磁盘", true), ..Default::default() }, Scene::Janitor, ask::TOOL));
    // Worker handed a PDF reads it with the PDF 工具箱 (a 定时任务 doesn't get it)
    let pdf = [skills::files::Material { artifact: 7, name: "论文.pdf".into() }];
    assert!(offers_pdf(true, true, false, &pdf) && !offers_pdf(true, false, false, &pdf) && !offers_pdf(true, true, false, &[]));
    let worker = Situation { ctx: ctx(true, false, false, offers_pdf(true, true, false, &pdf)), attachment_engines: vec!["pdf".into()], ..Default::default() };
    let got = names(&worker, Scene::Worker);
    assert!(got.iter().any(|t| t == "pdf_read") && got.iter().all(|t| !skills::enginekit::metered(t) || t == skills::web::TOOL), "{got:?}");
}

/// A skill of mine brings the tools it ticked, in a 子对话 only when that ticked the skill (not their 技能 too); a built-in
/// skill's tool comes with that skill. One that ticked the old pomelo_web_search gets the engine's web_tavily.
#[test]
fn my_skill_brings_its_tools() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let names = |s: &Situation, scene: Scene| offer(&youzi, env, &access, scene, s).map(|p| (p.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>(), p.skilled)).unwrap_or_default();
    let id = mine::save(&youzi, None, "---\nname: digest\ndescription: 回顾旧对话时用\n---\n\n先翻旧对话，再上网核对。", &[super::super::recall::TOOL.into(), skills::web::OLD_TOOL.into()]).unwrap();
    let side = Situation { ticked: Some(Ticked::default()), ..Default::default() };
    let (tools, skilled) = names(&side, Scene::Chat);
    assert!(!tools.iter().any(|t| t == super::super::recall::TOOL || t == skills::web::TOOL || t == mine::TOOL), "{tools:?}");
    assert!(!skilled.contains("digest"));
    let ticked = Situation { ticked: Some(Ticked { groups: vec![], mine: vec![id] }), ..Default::default() };
    let (tools, skilled) = names(&ticked, Scene::Chat);
    assert!([super::super::recall::TOOL, skills::web::TOOL, mine::TOOL].iter().all(|n| tools.iter().any(|t| t == n)), "{tools:?}");
    assert!(skilled.contains("- digest：回顾旧对话时用") && !skilled.contains("先翻旧对话"), "{skilled}");
    // a 定时任务 only gets the tools it may have
    let (tools, skilled) = names(&Situation::default(), Scene::Scheduled);
    assert!(tools.iter().any(|t| t == mine::TOOL) && tools.iter().any(|t| t == skills::web::TOOL) && !tools.iter().any(|t| t == super::super::recall::TOOL), "{tools:?}");
    assert!(skilled.contains("- digest："), "{skilled}");
    // off: nowhere
    mine::set(&youzi, id, false).unwrap();
    assert!(!names(&ticked, Scene::Chat).0.iter().any(|t| t == mine::TOOL));
}

/// Each 技能 switched off takes its tools (and only its) out of a reply; a 子对话 gets what it ticked, whatever the scene has.
#[test]
fn a_switch_takes_its_tools_away() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let all = |s: &Situation| -> Vec<String> {
        let p = offer(&youzi, env, &access, Scene::Chat, s).unwrap();
        p.tools.iter().chain(&p.deferred).map(|t| load::name(t).to_string()).collect()
    };
    let group_of = |n: &str| spec_of(n).map(|s| s.group).unwrap_or_else(|| skill_group(enginekit::skill_of(n)));
    let full = Situation {
        ctx: skills::Ctx { files: true, kb: true, text: true, pdf: true, tables: true, docs: true, slides: true },
        memo_groups: Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec()),
        attachment_engines: ["pdf", "word", "excel", "txt", "ppt", "image", "audio"].map(String::from).to_vec(),
        ..Default::default()
    };
    let before = all(&full);
    for g in GROUPS {
        assert!(before.iter().any(|n| group_of(n) == g), "{} has no tool", g.label());
        skills::set_on(&youzi, g.key(), false).unwrap();
        let now = all(&full);
        assert_eq!(now, before.iter().filter(|n| group_of(n) != g).cloned().collect::<Vec<_>>(), "{}", g.label());
        skills::set_on(&youzi, g.key(), true).unwrap();
    }
    for g in SIDE_GROUPS {
        let got = all(&Situation { ticked: Some(vec![g].into()), memo_groups: None, ..full.clone() });
        assert!(got.iter().any(|n| group_of(n) == g) && got.iter().all(|n| [g, Group::Kb, Group::Mine].contains(&group_of(n))), "{}: {got:?}", g.label());
    }
}

/// What a 子对话 ticked before 2.2.2 is today's 技能.
#[test]
fn old_ticks_are_today_s() {
    let t = |ks: &[&str]| ticks(&ks.iter().map(|k| k.to_string()).collect::<Vec<_>>()).join(" ");
    assert_eq!(t(&["data", "write", "search", "web", "files", "schedule", "open", "ask"]), SIDE_GROUPS.map(|g| g.key()).join(" "));
    assert_eq!(t(&["web"]), "ask works online");
    assert_eq!(t(&["online", "my:3", "side", "memory", "records", "my:3", "my:x"]), "records online my:3");
    assert_eq!(t(&[]), "");
    for (old, _) in OLD_TICKS {
        assert!(Group::of_key(old).is_none(), "{old}");
    }
}

/// 2.1.4: the old names in one table. A call, a tick of 我的技能, a card and what I wrote under an old name are today's;
/// The media aliases are also accepted by MCP.
#[test]
fn old_names_are_today_s() {
    // every old name: a tool that is offered somewhere (or the engine's), no old name is a tool of today
    for r in LEGACY {
        assert!(spec_of(r.new).is_some() || enginekit::catalog().has(r.new), "{}", r.new);
        assert!(spec_of(r.old).is_none() && handler(r.old).is_none(), "{}", r.old);
        if !r.with.0.is_empty() {
            assert_eq!(spec_of(r.new).and_then(|s| s.selector), Some(r.with.0), "{}", r.old);
        }
    }
    for r in LEGACY.iter().filter(|r| act::is_act(r.old)) {
        let (name, arguments) = current_call(r.old, "{}").unwrap();
        assert_eq!(current(r.old), r.new);
        assert_eq!(card_name(r.old), r.old);
        assert_eq!(write_operation(&name, &arguments), Some(r.old));
    }
    assert_eq!(modern("pomelo_books 和 pomelo_add_entry"), "pomelo_media（kind=books） 和 pomelo_write_entry（action=add）");
    assert_eq!(current("talk_recall"), super::super::recall::TOOL);
    assert_eq!(current("pomelo_todo"), "pomelo_todo");
    // a call: the action it stood for, unless it gave one
    assert_eq!(current_call("pomelo_qbank_job", r#"{"job":"柚子银行"}"#).unwrap(), (skills::qbank::TOOL.to_string(), r#"{"category":"job","job":"柚子银行"}"#.to_string()));
    assert_eq!(current_call("pomelo_schedules", "").unwrap(), (super::super::own::SCHEDULE.to_string(), r#"{"action":"list"}"#.to_string()));
    assert_eq!(current_call("fetch_page", r#"{"url":"u"}"#).unwrap().0, pub2md::FETCH_PAGE);
    assert!(current_call("pomelo_todo", "{}").is_none());
    let a = access(&pomelo(), false, &[]);
    for spec in SPECS.iter().filter(|s| s.handler == Handler::Act && s.selector == Some(ACTION)) {
        let def = act::definition(spec.name, &a).unwrap();
        assert!(missing(spec.name, "{}", true).unwrap().starts_with("缺：做什么"));
        assert!(outside(spec.name, r#"{"action":"delete"}"#, &[def]).is_some());
        // (one stored under its own name is refused by `outside` alone)
        assert!(act::is_act(spec.name) || write_operation(spec.name, r#"{"action":"delete"}"#).is_none());
    }
    assert_eq!(current_call("pomelo_books", r#"{"kind":"films","view":"list"}"#).unwrap().1, r#"{"kind":"books","view":"list"}"#);
    // text: whole names only
    assert_eq!(modern("先 talk_recall，再用 memory_edit 改；my_memory_edit 不动").as_ref(), "先 pomelo_recall，再用 pomelo_memory（action=edit） 改；my_memory_edit 不动");
    assert!(matches!(modern("没有旧名字"), std::borrow::Cow::Borrowed(_)));
    // a prompt part I changed before 2.1.4 goes with today's names; the 手册 shows what I wrote
    let c = crate::youzi::store::tests::memory_db();
    let key = crate::youzi::skills::md::key(skills::BOOKS);
    let mine = "先调用 pomelo_find_book。";
    crate::youzi::prompts::save(&c, &key, Some(mine)).unwrap();
    assert_eq!(crate::youzi::prompts::part(&c, &key), "先调用 pomelo_find_work（kind=book）。");
    assert_eq!(crate::youzi::prompts::changed(&c, &key).unwrap().as_deref(), Some(mine));
    // 我的技能: an old tick is today's tool (once), what I wrote reaches the model with today's names
    let one = mine::save(&c, None, "---\nname: write\ndescription: 记账\n---\n\n用 pomelo_add_entry。", &[act::ADD_ENTRY.into()]).unwrap();
    c.execute("UPDATE my_skills SET tools = ?1 WHERE id = ?2", rusqlite::params![r#"["pomelo_add_entry"]"#, one]).unwrap();
    let get = |id| mine::list(&c).unwrap().into_iter().find(|m| m.id == id);
    assert_eq!(get(one).unwrap().tools, ["pomelo_write_entry"]);
    let id = mine::save(&c, None, "---\nname: memo\ndescription: 用 memory_add 记\n---\n\n先 memory_find，再 memory_add。", &["memory_find".into(), "memory_add".into()]).unwrap();
    let m = get(id).unwrap();
    assert_eq!(m.tools, [super::super::memory::TOOL]);
    let text = mine::instructions(std::slice::from_ref(&m));
    assert!(text.contains("用 pomelo_memory（action=add） 记"), "{text}");
    assert!(mine::read(std::slice::from_ref(&m), r#"{"name":"memo"}"#).unwrap().contains("先 pomelo_memory（action=find），再 pomelo_memory（action=add）。"));
}

/// A 子对话 with one engine tool through a skill of mine has that tool, not its toolbox.
#[test]
fn a_ticked_tool_brings_only_itself() {
    let c = crate::youzi::store::tests::memory_db();
    let id = mine::save(&c, None, "---\nname: proof\ndescription: 校对\n---\n\n读完再说。", &["word_read".into()]).unwrap();
    let keys = KeyStore::memory();
    let env = Env { mode: crate::youzi::Mode::Real, keys: &keys };
    let ppt = mine::save(&c, None, "---\nname: edit-deck\ndescription: 改幻灯片\n---\n\n改文字", &["ppt_edit".into()]).unwrap();
    let s = Situation { ticked: Some(Ticked { groups: vec![], mine: vec![ppt] }), ctx: skills::Ctx { slides: true, ..Default::default() }, attachment_engines: vec!["ppt".into()], ..Default::default() };
    let p = offer(&c, env, &data::Access { cloud: true, ..Default::default() }, Scene::Chat, &s).unwrap();
    assert!(p.skilled.contains("ppt_edit 改文字") && !p.skilled.contains("ppt_chart") && !p.skilled.contains("ppt_object"), "{}", p.skilled);
    let names = |ticked: Ticked| {
        let s = Situation { ticked: Some(ticked), ctx: skills::Ctx { files: true, docs: true, ..Default::default() }, attachment_engines: vec!["word".into()], ..Default::default() };
        let p = offer(&c, env, &data::Access { cloud: true, ..Default::default() }, Scene::Chat, &s).unwrap();
        p.tools.iter().chain(&p.deferred).map(|d| load::name(d).to_string()).filter(|n| n.starts_with("word_")).collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(names(Ticked { groups: vec![], mine: vec![id] }).into_iter().collect::<Vec<_>>(), ["word_read"]);
    assert!(names(Ticked { groups: vec![Group::Office], mine: vec![id] }).contains("word_edit"));
}

/// The 自己做 rules say only what this reply can do.
#[test]
fn own_rules_follow_what_is_on() {
    assert_eq!(own_rules(&GROUPS), OWN_RULES);
    let only = own_rules(&[Group::Write]);
    assert!(only.starts_with("【缺了要问】") && only.contains("不要自己编") && !only.contains("加进知识库") && !only.contains("撤销"), "{only}");
    let timed = own_rules(&[Group::Schedule]);
    assert!(timed.starts_with("【自己做和缺了要问】你可以自己新建、修改、打开关掉、删掉定时任务\n") && timed.contains("Elen 能撤销") && timed.contains("- Elen 明确要删时才删定时任务") && !timed.contains("打开柚儿园") && !timed.contains("芝麻开门"), "{timed}");
}

/// Where nothing may be written (定时任务, Worker, DevJanitor, a 子对话 without 写记忆), the merged tools that write
/// aren't offered at all; 记忆本 only where it is written.
#[test]
fn read_only_places_get_no_writing_action() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let groups = Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec());
    let writing = [super::super::memory::TOOL, super::super::own::SCHEDULE, skills::qbank::TOOL, act::side::TOOL];
    for (scene, s) in [
        (Scene::Scheduled, Situation::default()),
        (Scene::Worker, Situation { unattended: true, ..Default::default() }),
        (Scene::Janitor, Situation::default()),
        (Scene::Chat, Situation { ticked: Some(vec![Group::Data, Group::Web].into()), ..Default::default() }),
    ] {
        let plan = offer(&youzi, env, &access, scene, &s).unwrap_or_default();
        let got: Vec<&str> = plan.tools.iter().chain(&plan.deferred).map(load::name).collect();
        assert!(got.iter().all(|t| !writing.contains(t)), "{scene:?}: {got:?}");
    }
    let main = offer(&youzi, env, &access, Scene::Chat, &Situation { memo_groups: groups, ..Default::default() }).unwrap();
    let main_all: Vec<&str> = main.tools.iter().chain(&main.deferred).map(load::name).collect();
    assert!(writing.iter().all(|w| main_all.contains(&w)), "{main_all:?}");
}

#[test]
fn ppt_and_media_follow_the_available_files() {
    let c = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let acc = access(&pomelo(), true, &[]);
    let mut s = Situation::default();
    let plain = offer(&c, env, &acc, Scene::Chat, &s).unwrap();
    assert_eq!(plain.deferred.iter().map(load::name).filter(|n| n.starts_with("ppt_")).collect::<Vec<_>>(), ["ppt_template_info", "ppt_create"]);
    s.ctx.slides = true;
    let deck = offer(&c, env, &acc, Scene::Chat, &s).unwrap();
    assert!(["ppt_chart", "ppt_object", "ppt_edit"].iter().all(|n| deck.deferred.iter().any(|t| load::name(t) == *n)));
    s.ctx = ctx(false, true, false, true);
    let kb = offer(&c, env, &acc, Scene::Chat, &s).unwrap();
    let names: Vec<_> = kb.deferred.iter().map(load::name).collect();
    assert!(["image_info", "image_ocr", "image_crop", "image_find", "image_prep", "image_render_svg", "audio_read", "audio_find", "audio_info", "ppt_edit"].iter().all(|n| names.contains(n)));
    assert!(!names.contains(&"audio_transcribe") && !names.contains(&"audio_prep"));
    s.ctx = ctx(true, false, false, false);
    s.attachment_engines = vec!["image".into()];
    let picture = offer(&c, env, &acc, Scene::Chat, &s).unwrap();
    assert!(!picture.skilled.contains("pdf_read"));
    assert_eq!(picture.deferred.iter().map(load::name).filter(|n| n.starts_with("pdf_")).collect::<Vec<_>>(), ["pdf_compose_images"]);
}
