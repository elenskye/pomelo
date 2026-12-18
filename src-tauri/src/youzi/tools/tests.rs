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
    skills::Ctx { files, kb, text, scheduled: false, pdf, tables: false, docs: false }
}

fn cases() -> Vec<Case> {
    let plain = |name, cloud, scene| Case { name, cloud, hidden: &[], scene, situation: Situation::default(), mode: Mode::Mock, keys: &[], mine: false };
    vec![
        plain("chat_cloud", true, Scene::Chat),
        Case { hidden: &["finance", "books", "rater", "seeker", "janitor", "list/1"], ..plain("chat_hidden", true, Scene::Chat) },
        Case { hidden: &["todo", "books", "films", "games", "drawing", "packing", "finance", "jobs", "notes", "articles", "days", "bookmarks", "list/1", "progress/2", "janitor", "rater", "seeker"], ..plain("chat_all_hidden", true, Scene::Chat) },
        Case { situation: Situation { ctx: skills::Ctx { scheduled: true, ..ctx(false, false, false, false) }, ..Default::default() }, ..plain("scheduled", true, Scene::Scheduled) },
        Case { situation: Situation { ctx: ctx(true, false, true, true), ..Default::default() }, ..plain("chat_files", true, Scene::Chat) },
        // a Word document attached: Word 工具箱's reads and writes
        Case { situation: Situation { ctx: skills::Ctx { docs: true, ..ctx(true, false, false, false) }, ..Default::default() }, ..plain("chat_docs", true, Scene::Chat) },
        // a skill of mine ticking 翻旧对话 and 书单检索 by their old names: today's tools (书单检索 brings 影单检索 along)
        Case { mine: true, ..plain("chat_mine", true, Scene::Chat) },
        // Pub2MD's own (its search loop: pub2md/search.rs; the 手册 lists them)
        plain("pub2md", true, Scene::Pub2md),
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
    let with_mine = crate::youzi::store::tests::memory_db();
    let id = mine::save(&with_mine, None, "---\nname: digest\ndescription: 回顾旧对话、核对书时用 talk_recall 和 pomelo_find_book\n---\n\n先 talk_recall，再 pomelo_find_book。", &["talk_recall".into(), "pomelo_find_book".into()]).unwrap();
    mine::set(&with_mine, id, Some(true), Some(true)).unwrap();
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
fn main_tool_budget() {
    use crate::youzi::context::estimate;
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let case = cases().into_iter().find(|c| c.name == "chat_main").unwrap();
    let plan = offer(&youzi, Env { mode: case.mode, keys: &keys }, &access(&pomelo, case.cloud, case.hidden), case.scene, &case.situation).unwrap();
    let tokens = estimate(&serde_json::to_string(&plan.tools).unwrap());
    eprintln!("chat_main: {} tools, {tokens} tokens", plan.tools.len());
    assert!(tokens <= 11000 && plan.tools.len() <= 37);
    for t in &plan.tools {
        let name = t["function"]["name"].as_str().unwrap();
        if ["pomelo_open", "pomelo_memory", "pomelo_delegate", "pomelo_articles"].contains(&name) {
            let cost = estimate(&t.to_string());
            eprintln!("{name}: {cost} tokens");
            assert!(cost <= 500, "{name}: {cost}");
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
    assert_eq!((pdf.skill.as_deref(), pdf.who.as_slice()), (Some("general-pdf-toolkit"), ["对话", "复盘记录", "Worker"].as_slice()));
    // an engine tool's name in Chinese is the engine's own short name
    assert_eq!(pdf.label, cat.tools.iter().find(|t| t.1.name == "pdf_read").unwrap().1.title);
    // a merged tool: its skills, its fields per action
    let qbank = listed.iter().find(|t| t.name == skills::qbank::TOOL).unwrap();
    assert_eq!(qbank.skill.as_deref(), Some("rater-qbank-resume · rater-qbank-general · rater-qbank-job"));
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
    let sched = own::SCHEDULE;
    let full = r#"{"action":"add","name":"下周计划","every":"week","day":7,"at":"20:00","prompt":"提醒我做下周计划"}"#;
    assert_eq!(missing(sched, full, true), None);
    let no_time = r#"{"action":"add","name":"下周计划","every":"week","day":7,"at":" ","prompt":"提醒我做下周计划"}"#;
    let told = missing(sched, no_time, true).unwrap();
    assert!(told.starts_with("缺：几点。") && told.contains(ask::TOOL) && told.contains("不要自己编"), "{told}");
    // no 问我 (a model or a task that can't ask): in the reply
    let told = missing(sched, r#"{"action":"add","every":"day"}"#, false).unwrap();
    assert!(told.starts_with("缺：名称、几点、到点做什么。") && told.contains("在回复里直接问我") && !told.contains(ask::TOOL), "{told}");
    // any of a|b will do; reads, unknown tools and bad JSON aren't this check's
    assert_eq!(missing("pomelo_write_entry", r#"{"action":"edit","on":"2026-11-02","amount":30}"#, true), None);
    assert!(missing("pomelo_write_entry", r#"{"action":"edit","amount":30}"#, true).unwrap().starts_with("缺：哪一笔"));
    assert!(missing(act::kb::TOOL, r#"{"library":"工作"}"#, true).is_some());
    assert_eq!(missing("pomelo_todo", "{}", true), None);
    assert_eq!(missing(sched, "不是 JSON", true), None);
    // every week / month / year without its day is missing it too (not a failed check)
    for every in ["week", "month", "year"] {
        let told = missing(sched, &format!(r#"{{"action":"add","name":"下周计划","every":"{every}","at":"20:00","prompt":"提醒我"}}"#), true).unwrap();
        assert!(told.starts_with("缺：哪天。") && told.contains(ask::TOOL), "{told}");
    }
    assert!(missing(sched, r#"{"action":"add","every":"week"}"#, false).unwrap().starts_with("缺：名称、几点、到点做什么、哪天。"));
    assert_eq!(missing(sched, r#"{"action":"add","name":"喝水","every":"day","at":"08:00","prompt":"提醒我喝水"}"#, true), None);
    // a merged tool: what it does first, then only what that action needs (each action's own list)
    assert!(missing(sched, "{}", true).unwrap().starts_with("缺：做什么。"));
    assert_eq!(missing(sched, r#"{"action":"list"}"#, true), None);
    assert!(missing(sched, r#"{"action":"edit"}"#, true).unwrap().starts_with("缺：哪个定时任务。"));
    assert!(missing(sched, r#"{"action":"delete"}"#, true).unwrap().starts_with("缺：哪个定时任务。"));
    assert_eq!(missing(sched, r#"{"action":"edit","id":3,"enabled":false}"#, true), None);
    let memo = super::super::memory::TOOL;
    for (args, first) in [(r#"{"action":"add","content":"x"}"#, "缺：哪个组。"), (r#"{"action":"edit"}"#, "缺：哪一条。"), (r#"{"action":"merge","content":"x"}"#, "缺：哪几条。"), (r#"{"action":"move","id":1}"#, "缺：常驻还是档案。"), (r#"{"action":"delete"}"#, "缺：哪一条。")] {
        assert!(missing(memo, args, true).unwrap().starts_with(first), "{args}");
    }
    for args in [r#"{"action":"find","query":"x"}"#, r#"{"action":"tidy"}"#, r#"{"action":"edit","id":2}"#] {
        assert_eq!(missing(memo, args, true), None, "{args}");
    }
    assert!(missing(skills::qbank::TOOL, r#"{"count":3}"#, true).unwrap().starts_with("缺：哪类题。"));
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
    assert!(got.iter().any(|t| t == "pdf_read") && got.iter().all(|t| !skills::enginekit::metered(t) || t == skills::web::TOOL), "{got:?}");
}

/// 2.0 P8: a skill of mine brings the tools it ticked only when it's in use (asked for, or automatic), even in a
/// 子对话 that ticked none of their groups; a built-in skill's tool comes with that skill. One that ticked the old
/// pomelo_web_search gets the engine's web_tavily.
#[test]
fn my_skill_brings_its_tools_when_asked_for() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let keys = KeyStore::memory();
    let env = Env { mode: Mode::Mock, keys: &keys };
    let access = access(&pomelo, true, &[]);
    let names = |s: &Situation, scene: Scene| offer(&youzi, env, &access, scene, s).map(|p| (p.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>(), p.skilled)).unwrap_or_default();
    let id = mine::save(&youzi, None, "---\nname: digest\ndescription: 回顾旧对话时用\n---\n\n先翻旧对话，再上网核对。", &[super::super::recall::TOOL.into(), skills::web::OLD_TOOL.into()]).unwrap();
    let side = Situation { groups: Some(vec![]), ..Default::default() };
    let (tools, skilled) = names(&side, Scene::Chat);
    assert!(!tools.iter().any(|t| t == super::super::recall::TOOL || t == skills::web::TOOL || t == mine::TOOL), "{tools:?}");
    assert!(!skilled.contains("digest"));
    let asked = Situation { asked: vec![format!("{}{id}", mine::PREFIX)], ..side.clone() };
    let (tools, skilled) = names(&asked, Scene::Chat);
    assert!([super::super::recall::TOOL, skills::web::TOOL, mine::TOOL].iter().all(|n| tools.iter().any(|t| t == n)), "{tools:?}");
    assert!(skilled.contains("/digest：回顾旧对话时用") && skilled.contains("先翻旧对话，再上网核对。") && !skilled.contains("要求用「general-web-search」"), "{skilled}");
    // a 定时任务 only gets the automatic ones (and only the tools it may have)
    assert!(!names(&Situation::default(), Scene::Scheduled).0.iter().any(|t| t == mine::TOOL));
    mine::set(&youzi, id, None, Some(true)).unwrap();
    let (tools, skilled) = names(&Situation::default(), Scene::Scheduled);
    assert!(tools.iter().any(|t| t == mine::TOOL) && tools.iter().any(|t| t == skills::web::TOOL) && !tools.iter().any(|t| t == super::super::recall::TOOL), "{tools:?}");
    assert!(skilled.contains("/digest") && !skilled.contains("先翻旧对话"), "{skilled}");
}

/// 2.1.4: the old names in one table. A call, a tick of 我的技能, a card and what I wrote under an old name are today's;
/// The media aliases are also accepted by MCP.
#[test]
fn old_names_are_today_s() {
    // every old name: a tool that is offered somewhere (or the engine's), no old name is a tool of today
    for r in LEGACY {
        assert!(spec_of(r.new).is_some() || r.new == skills::web::TOOL, "{}", r.new);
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
    let a = data::Access::default();
    for spec in SPECS.iter().filter(|s| s.handler == Handler::Act && s.selector == Some(ACTION)) {
        let def = act::definition(spec.name, &a).unwrap();
        assert!(missing(spec.name, "{}", true).unwrap().starts_with("缺：做什么"));
        assert!(outside(spec.name, r#"{"action":"delete"}"#, &[def]).is_some());
        assert!(write_operation(spec.name, r#"{"action":"delete"}"#).is_none());
    }
    assert_eq!(current_call("pomelo_books", r#"{"kind":"films","view":"list"}"#).unwrap().1, r#"{"kind":"books","view":"list"}"#);
    // text: whole names only
    assert_eq!(modern("先 talk_recall，再用 memory_edit 改；my_memory_edit 不动").as_ref(), "先 pomelo_recall，再用 pomelo_memory（action=edit） 改；my_memory_edit 不动");
    assert!(matches!(modern("没有旧名字"), std::borrow::Cow::Borrowed(_)));
    // a prompt part I changed before 2.1.4 goes with today's names; the 手册 shows what I wrote
    let c = crate::youzi::store::tests::memory_db();
    let key = crate::youzi::skills::md::key(skills::BOOKS);
    let mine = "---\nname: general-book-lookup\ndescription: 查书时用\n---\n\n先调用 pomelo_find_book。";
    crate::youzi::prompts::save(&c, &key, Some(mine)).unwrap();
    assert_eq!(crate::youzi::prompts::part(&c, &key), "---\nname: general-book-lookup\ndescription: 查书时用\n---\n\n先调用 pomelo_find_work（kind=book）。");
    assert_eq!(crate::youzi::prompts::changed(&c, &key).unwrap().as_deref(), Some(mine));
    // 我的技能: an old tick is today's tool (once), what I wrote reaches the model with today's names
    let one = mine::save(&c, None, "---\nname: write\ndescription: 记账\n---\n\n用 pomelo_add_entry。", &[act::ADD_ENTRY.into()]).unwrap();
    c.execute("UPDATE my_skills SET tools = ?1 WHERE id = ?2", rusqlite::params![r#"["pomelo_add_entry"]"#, one]).unwrap();
    assert_eq!(mine::get(&c, one).unwrap().unwrap().tools, ["pomelo_write_entry"]);
    let id = mine::save(&c, None, "---\nname: memo\ndescription: 用 memory_add 记\n---\n\n先 memory_find，再 memory_add。", &["memory_find".into(), "memory_add".into()]).unwrap();
    let m = mine::get(&c, id).unwrap().unwrap();
    assert_eq!(m.tools, [super::super::memory::TOOL]);
    let text = mine::instructions(std::slice::from_ref(&m), &[m.key()]);
    assert!(text.contains("用 pomelo_memory（action=add） 记") && text.contains("先 pomelo_memory（action=find），再 pomelo_memory（action=add）。"), "{text}");
    assert!(mine::read(std::slice::from_ref(&m), r#"{"name":"memo"}"#).contains("pomelo_memory（action=find）"));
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
        (Scene::Scheduled, Situation { ctx: skills::Ctx { scheduled: true, ..Default::default() }, ..Default::default() }),
        (Scene::Worker, Situation { unattended: true, ..Default::default() }),
        (Scene::Janitor, Situation::default()),
        (Scene::Chat, Situation { groups: Some(vec![Group::Data, Group::Web]), ..Default::default() }),
    ] {
        let got: Vec<String> = offer(&youzi, env, &access, scene, &s).map(|p| p.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect()).unwrap_or_default();
        assert!(got.iter().all(|t| !writing.contains(&t.as_str())), "{scene:?}: {got:?}");
    }
    let main: Vec<String> = offer(&youzi, env, &access, Scene::Chat, &Situation { memo_groups: groups, ..Default::default() }).unwrap().tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect();
    assert!(writing.iter().all(|w| main.iter().any(|t| t == w)), "{main:?}");
}
