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
}

fn ctx(files: bool, kb: bool, text: bool, pdf: bool) -> skills::Ctx {
    skills::Ctx { files, kb, text, scheduled: false, pdf, tables: false, docs: false }
}

fn cases() -> Vec<Case> {
    let plain = |name, cloud, scene| Case { name, cloud, hidden: &[], scene, situation: Situation::default(), mode: Mode::Mock, keys: &[] };
    vec![
        plain("chat_cloud", true, Scene::Chat),
        plain("chat_local", false, Scene::Chat),
        Case { hidden: &["finance", "books", "rater", "seeker", "janitor", "list/1"], ..plain("chat_hidden", true, Scene::Chat) },
        Case { hidden: &["todo", "books", "films", "games", "drawing", "packing", "finance", "jobs", "notes", "articles", "days", "bookmarks", "list/1", "progress/2", "janitor", "rater", "seeker"], ..plain("chat_all_hidden", false, Scene::Chat) },
        Case { situation: Situation { ctx: skills::Ctx { scheduled: true, ..ctx(false, false, false, false) }, ..Default::default() }, ..plain("scheduled", true, Scene::Scheduled) },
        Case { situation: Situation { ctx: ctx(true, false, true, true), ..Default::default() }, ..plain("chat_files", false, Scene::Chat) },
        // a table attached: Excel 工具箱's reads (mock mode: nothing that borrows Excel)
        Case { situation: Situation { ctx: skills::Ctx { tables: true, ..ctx(true, false, false, false) }, ..Default::default() }, ..plain("chat_tables", true, Scene::Chat) },
        Case { situation: Situation { ctx: ctx(false, true, true, true), asked: vec![skills::WEB.into(), skills::BOOKS.into()], ..Default::default() }, ..plain("chat_kb_asked", true, Scene::Chat) },
        Case { situation: Situation { memo_groups: Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec()), ..Default::default() }, ..plain("chat_main", true, Scene::Chat) },
        // 子对话 (2.0 P6): nothing ticked (查知识库 only, with a 知识库); some groups and 写记忆
        Case { situation: Situation { ctx: ctx(false, true, false, false), groups: Some(vec![]), ..Default::default() }, ..plain("side_bare", true, Scene::Chat) },
        Case {
            situation: Situation { groups: Some(vec![Group::Data, Group::Web, Group::Ask]), memo_groups: Some(crate::youzi::memory::START_GROUPS.map(String::from).to_vec()), ..Default::default() },
            ..plain("side_some", true, Scene::Chat)
        },
        plain("record", true, Scene::Record),
        // Worker (2.0 P7): its files, reading like a 定时任务 (no one to ask)
        Case { situation: Situation { ctx: skills::Ctx { scheduled: true, tables: true, ..ctx(true, false, true, true) }, ..Default::default() }, ..plain("worker", true, Scene::Worker) },
        plain("janitor_cloud", true, Scene::Janitor),
        Case { situation: Situation { unattended: true, ..Default::default() }, ..plain("janitor_unattended", true, Scene::Janitor) },
        plain("janitor_local", false, Scene::Janitor),
        Case { situation: Situation { ctx: ctx(true, true, false, true), ..Default::default() }, mode: Mode::Real, ..plain("real_no_keys", true, Scene::Chat) },
        Case {
            situation: Situation { ctx: skills::Ctx { tables: true, ..ctx(true, true, false, true) }, asked: vec![skills::WEB.into()], ..Default::default() },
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
    with_writing(&mut plan, pomelo, &access, TODAY, case.scene, &case.situation);
    let data_part = if plan.own { String::new() } else { data::instructions(TODAY, &access, plan.verify) };
    format!(
        "== tools\n{}\n== 查数据\n{}\n== 记数据\n{}\n== 技能\n{}\n== forced {:?} · reads_files {} · verify {} · own {}\n",
        serde_json::to_string_pretty(&plan.tools).unwrap(),
        data_part,
        plan.writing,
        plan.skilled,
        plan.forced,
        plan.reads_files,
        plan.verify,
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
    let write = std::env::var_os("POMELO_SNAPSHOT_WRITE").is_some();
    let mut differ = vec![];
    for case in cases() {
        let got = render(&case, &pomelo, &youzi);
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

/// In the mock's window (and a 32K local model's) a chat keeps its tools: the definitions and the room kept for results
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
        with_writing(&mut plan, &pomelo, &access, TODAY, case.scene, &case.situation);
        let kept = estimate(&serde_json::to_string(&plan.tools).unwrap()) + 64 + reserve(MOCK_WINDOW);
        let left = MOCK_WINDOW - kept;
        let base = estimate(&[data::instructions(TODAY, &access, plan.verify), plan.writing.clone(), plan.skilled.clone()].concat()) + 1000;
        assert!(base + reserve(left) <= left, "{}：工具 {kept}，说明 {base}，放不进 {MOCK_WINDOW}", case.name);
        // the recent text's budget keeps room for them (context.rs `raw_budget`)
        let tools_and_rules = kept - reserve(MOCK_WINDOW) + base - 1000;
        assert!(tools_and_rules <= crate::youzi::context::TOOLS_ROOM, "{}：工具和说明 {tools_and_rules} 超过 TOOLS_ROOM", case.name);
    }
}

#[test]
fn entries_hold_together() {
    use std::collections::HashSet;
    // one entry per name; every skill reaches some scene
    let names: HashSet<&str> = SPECS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), SPECS.len());
    assert!(skills::SKILLS.iter().all(|sk| !skill_scenes(sk.key).is_empty()));
    assert!(skills::SKILLS.iter().filter(|sk| ![skills::PDF, skills::EXCEL, skills::WORD].contains(&sk.key)).all(|sk| spec_of(sk.tool).is_some_and(|s| s.skill == Some(sk.key))));
    // the skills that propose: the 题库 SKILLs; the file toolboxes change files themselves (Excel's and Word's are the
    // engine's: below)
    let proposing: Vec<&str> = SPECS.iter().filter(|s| s.effect == Effect::Propose).filter_map(|s| s.skill).collect();
    assert_eq!(proposing, [skills::QBANK_RESUME, skills::QBANK_GENERAL, skills::QBANK_JOB]);
    let direct: Vec<&str> = SPECS.iter().filter(|s| s.effect == Effect::Direct).map(|s| s.name).collect();
    assert_eq!(direct, [toolbox::TEXT_TOOL]);
    // the engine's: reads, and Excel's and Word's write tools that change the file at the reply's end
    assert_eq!(effect("excel_read"), Some(Effect::Read));
    assert_eq!(effect("excel_edit"), enginekit::known().has("excel_edit").then_some(Effect::Direct));
    assert_eq!(effect("word_edit"), enginekit::known().has("word_edit").then_some(Effect::Direct));
    // a 定时任务 writes no Pomelo data: only reads, and the file toolboxes (their cards wait in the conversation)
    assert!(SPECS.iter().filter(|s| s.scenes.contains(&Scene::Scheduled)).all(|s| s.effect == Effect::Read || matches!(s.handler, Handler::Text)));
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
    assert_eq!((pdf.skill, pdf.who.as_slice()), (Some("general-pdf-toolkit"), ["对话", "复盘记录", "Worker"].as_slice()));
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
        assert_eq!(t.fields.len(), s.fields.len());
    }
    assert!(SPECS.iter().filter(|s| s.effect == Effect::Read).all(|s| s.fields.is_empty()));
}

#[test]
fn a_call_missing_what_it_needs_is_told_to_ask() {
    let full = r#"{"name":"下周计划","every":"week","day":7,"at":"20:00","prompt":"提醒我做下周计划"}"#;
    assert_eq!(missing(own::SCHEDULE_ADD, full, true), None);
    let no_time = r#"{"name":"下周计划","every":"week","day":7,"at":" ","prompt":"提醒我做下周计划"}"#;
    let told = missing(own::SCHEDULE_ADD, no_time, true).unwrap();
    assert!(told.starts_with("缺：几点。") && told.contains(ask::TOOL) && told.contains("不要自己编"), "{told}");
    // a local model (no 问我): in the reply
    let told = missing(own::SCHEDULE_ADD, r#"{"every":"day"}"#, false).unwrap();
    assert!(told.starts_with("缺：名称、几点、到点做什么。") && told.contains("在回复里直接问我") && !told.contains(ask::TOOL), "{told}");
    // any of a|b will do; reads, unknown tools and bad JSON aren't this check's
    assert_eq!(missing(act::EDIT_ENTRY, r#"{"on":"2026-11-02","amount":30}"#, true), None);
    assert!(missing(act::EDIT_ENTRY, r#"{"amount":30}"#, true).unwrap().starts_with("缺：哪一笔"));
    assert!(missing(act::kb::TOOL, r#"{"library":"工作"}"#, true).is_some());
    assert_eq!(missing("pomelo_todo", "{}", true), None);
    assert_eq!(missing(own::SCHEDULE_ADD, "不是 JSON", true), None);
    // every week / month / year without its day is missing it too (not a failed check)
    for every in ["week", "month", "year"] {
        let told = missing(own::SCHEDULE_ADD, &format!(r#"{{"name":"下周计划","every":"{every}","at":"20:00","prompt":"提醒我"}}"#), true).unwrap();
        assert!(told.starts_with("缺：哪天。") && told.contains(ask::TOOL), "{told}");
    }
    assert!(missing(own::SCHEDULE_ADD, r#"{"every":"week"}"#, false).unwrap().starts_with("缺：名称、几点、到点做什么、哪天。"));
    assert_eq!(missing(own::SCHEDULE_ADD, r#"{"name":"喝水","every":"day","at":"08:00","prompt":"提醒我喝水"}"#, true), None);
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
    // a 子对话 that ticked any group may ask (a cloud model); one that ticked none may not
    assert!(has(&Situation { groups: Some(vec![Group::Web]), ..Default::default() }, Scene::Chat, ask::TOOL));
    assert!(!has(&Situation { groups: Some(vec![]), ..Default::default() }, Scene::Chat, ask::TOOL));
    let local = super::data::Access { cloud: false, ..access.clone() };
    assert!(!offer(&youzi, env, &local, Scene::Chat, &Situation { groups: Some(vec![Group::Web]), ..Default::default() }).unwrap().tools.iter().any(|t| t["function"]["name"] == ask::TOOL));
    // the main conversation delegates; a 临时会话 doesn't
    assert!(has(&Situation::default(), Scene::Chat, super::super::delegate::TOOL));
    assert!(!has(&Situation { temp: true, ..Default::default() }, Scene::Chat, super::super::delegate::TOOL));
    // a delegated DevJanitor has nobody to answer
    assert!(has(&Situation { unattended: unattended("看看磁盘", false), ..Default::default() }, Scene::Janitor, ask::TOOL));
    assert!(!has(&Situation { unattended: unattended("看看磁盘", true), ..Default::default() }, Scene::Janitor, ask::TOOL));
    // Worker handed a PDF reads it with the PDF 工具箱 (a 定时任务 doesn't get it)
    let pdf = [skills::files::Material { artifact: 7, name: "论文.pdf".into() }];
    assert!(offers_pdf(true, true, false, &pdf) && !offers_pdf(true, false, false, &pdf) && !offers_pdf(true, true, false, &[]));
    let worker = Situation { ctx: skills::Ctx { scheduled: true, ..ctx(true, false, false, offers_pdf(true, true, false, &pdf)) }, ..Default::default() };
    let got = names(&worker, Scene::Worker);
    assert!(got.iter().any(|t| t == "pdf_read") && got.iter().all(|t| !skills::enginekit::metered(t)), "{got:?}");
}

/// 2.0 P8: a skill of mine brings the tools it ticked only when it's in use (asked for, or automatic), even in a
/// 子对话 that ticked none of their groups; a built-in skill's tool comes with that skill.
#[test]
fn my_skill_brings_its_tools_when_asked_for() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let names = |s: &Situation, scene: Scene| offer(&youzi, env, &access, scene, s).map(|p| (p.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>(), p.skilled)).unwrap_or_default();
    let id = mine::save(&youzi, None, "---\nname: digest\ndescription: 回顾旧对话时用\n---\n\n先翻旧对话，再上网核对。", &[super::super::recall::TOOL.into(), skills::WEB_TOOL.into()]).unwrap();
    let side = Situation { groups: Some(vec![]), ..Default::default() };
    let (tools, skilled) = names(&side, Scene::Chat);
    assert!(!tools.iter().any(|t| t == super::super::recall::TOOL || t == skills::WEB_TOOL || t == mine::TOOL), "{tools:?}");
    assert!(!skilled.contains("digest"));
    let asked = Situation { asked: vec![format!("{}{id}", mine::PREFIX)], ..side.clone() };
    let (tools, skilled) = names(&asked, Scene::Chat);
    assert!([super::super::recall::TOOL, skills::WEB_TOOL, mine::TOOL].iter().all(|n| tools.iter().any(|t| t == n)), "{tools:?}");
    assert!(skilled.contains("/digest：回顾旧对话时用") && skilled.contains("先翻旧对话，再上网核对。") && !skilled.contains("要求用「general-web-search」"), "{skilled}");
    // a 定时任务 only gets the automatic ones (and only the tools it may have)
    assert!(!names(&Situation::default(), Scene::Scheduled).0.iter().any(|t| t == mine::TOOL));
    mine::set(&youzi, id, None, Some(true)).unwrap();
    let (tools, skilled) = names(&Situation::default(), Scene::Scheduled);
    assert!(tools.iter().any(|t| t == mine::TOOL) && tools.iter().any(|t| t == skills::WEB_TOOL) && !tools.iter().any(|t| t == super::super::recall::TOOL), "{tools:?}");
    assert!(skilled.contains("/digest") && !skilled.contains("先翻旧对话"), "{skilled}");
}
