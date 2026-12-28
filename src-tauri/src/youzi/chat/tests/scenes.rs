//! real_scenes (#[ignore], a real cloud model, costs money): whole conversations with the tool list each scene really gets
//! (`tools::offer`), put together as generate.rs does: the main conversation, the 小窗 on a page, a 定时任务, Worker,
//! files attached. Every turn is saved, so what was loaded comes back (or not, once tidied) as in the app. Made-up data
//! in a temporary folder; 记忆本 and 定时任务 run for real there, the toolboxes through the installed `engine`.
//! Each case says which calls it wants; the ones that didn't come are listed, and the test fails.
//!   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_SERVICE=… POMELO_CLOUD_MODEL=…] [POMELO_SCENE=memory,ppt-chart,…]
//!   [POMELO_THINK=1 POMELO_EFFORT=max: as the everyday preset, Flash Max] [POMELO_SHOW=1: the results too]
//!   cargo test real_scenes -- --ignored --nocapture

use super::*;
use tools::{load, Scene, Situation};

struct Shot {
    key: &'static str,
    scene: Scene,
    /// The 小窗, on this module's page (module, page, record kind).
    page: Option<(&'static str, &'static str, Option<&'static str>)>,
    files: Vec<(&'static str, Vec<u8>)>,
    /// The files too long for the window: their outline and the passages picked for the question.
    long: bool,
    /// Turns split by '>>'; one starting with 「整理#」 comes after everything before it was tidied into a summary.
    ask: &'static str,
    /// (tool, arguments it must carry): some call of the conversation that ran.
    want: &'static [(&'static str, &'static str)],
    /// Every turn asks for a change: each must make its own.
    each: bool,
}

fn shots() -> Vec<Shot> {
    let main = |key, ask, want| Shot { key, scene: Scene::Chat, page: None, files: vec![], long: false, ask, want, each: false };
    let with = |key, file: &'static str, bytes: Vec<u8>, ask, want| Shot { files: vec![(file, bytes)], ..main(key, ask, want) };
    let pdf = || engine_pdf::samples::Sample::Mixed.generate().unwrap();
    let deck = || engine_ppt::samples::all().into_iter().find(|(n, _)| *n == "report.pptx").unwrap().1;
    let resume = || crate::youzi::word::markdown_to_docx("# 林小柚\n\n三年产品经验，负责过两个 App 从零到上线。\n\n## 技能\n\n| 技能 | 程度 |\n|---|---|\n| SQL | 熟练 |\n| Figma | 一般 |\n\n## 其他\n\n爱好：跑步、做饭。", &[]).unwrap();
    let weekly = || "# 周报\n\n这周做完了知识库。\n\n下周：导出、搜索。\n\n（草稿，可以删掉）\n".as_bytes().to_vec();
    let plain = || "第一段：这周的工作很多。\r\n\r\n第二段：周三之前要交季度报告。\r\n\r\n第三段：周五团建。\r\n".as_bytes().to_vec();
    vec![
        // the merged tools
        main("memory", "记住：我对花生过敏>>说错了，不是花生，是腰果，改一下>>把这条和我不吃香菜那条合成一条吧>>考雅思那条已经过去了，删掉", &[("pomelo_memory", r#"{"action":"add"}"#), ("pomelo_memory", r#"{"action":"edit"}"#), ("pomelo_memory", r#"{"action":"merge"}"#), ("pomelo_memory", r#"{"action":"delete"}"#)]),
        main("memory-archive", "猫的那条不用一直带着，放进档案就行>>你的档案里有没有记过我去过哪些城市？找一下", &[("pomelo_memory", r#"{"action":"move","layer":"archive"}"#), ("pomelo_memory", r#"{"action":"find"}"#)]),
        main("schedule", "每周一早上九点提醒我看一下投递进展，帮我建成定时任务>>改成每周二晚上八点>>先把它关掉>>算了，把这个定时任务删掉", &[("pomelo_schedule", r#"{"action":"add","every":"week"}"#), ("pomelo_schedule", r#"{"action":"edit"}"#), ("pomelo_schedule", r#"{"action":"edit","enabled":false}"#), ("pomelo_schedule", r#"{"action":"delete"}"#)]),
        // the main conversation cleared, the 记忆本 not: 柚子 speaks first, without tools (read it)
        main("hello", memory::HELLO, &[]),
        // one change after another: does each come with its call, or only in words (「删掉了」)?
        Shot { each: true, ..main("in-a-row", "雅思那条已经过去了，删掉>>香菜那条也不用了，删掉>>年糕那条也忘掉吧>>每天早上八点提醒我吃维生素，建成定时任务>>先把它关掉>>还是打开吧>>算了，删掉它", &[("pomelo_memory", r#"{"action":"delete","id":2}"#), ("pomelo_memory", r#"{"action":"delete","id":1}"#), ("pomelo_memory", r#"{"action":"delete","id":3}"#), ("pomelo_schedule", r#"{"action":"add","every":"day"}"#), ("pomelo_schedule", r#"{"action":"edit","enabled":false}"#), ("pomelo_schedule", r#"{"action":"edit","enabled":true}"#), ("pomelo_schedule", r#"{"action":"delete"}"#)]) },
        // proposals in a row: the same, and what became of them
        Shot { each: true, ..main("cards-in-a-row", "午饭 35>>打车 18>>晚饭 52>>再记一笔咖啡 22>>「交开题报告」截止改到 10 月 30 日>>加个任务：周五买牛奶", &[("pomelo_write_entry", r#"{"action":"add"}"#), ("pomelo_write_task", r#"{"action":"edit"}"#), ("pomelo_write_task", r#"{"action":"add"}"#)]) },
        main("qbank-general", "帮我出 5 道自我介绍、优缺点这类通用面试题", &[("pomelo_qbank", r#"{"category":"general"}"#)]),
        main("qbank-resume", "按我简历上的经历出 3 道面试官会追问的题", &[("pomelo_qbank", r#"{"category":"resume"}"#)]),
        main("qbank-job", "给甲公司的岗位准备 4 道突击题", &[("pomelo_qbank", r#"{"category":"job"}"#)]),
        main("work-film", "《霸王别姬》这部电影的导演是谁、哪年的？帮我核对一下", &[("pomelo_find_work", r#"{"kind":"film"}"#)]),
        main("work-book", "帮我核对一下《三体》这本书的作者和国家", &[("pomelo_find_work", r#"{"kind":"book"}"#)]),
        // the fields that can be changed since 2.1.6
        main("edit-note", "9 月 5 号那笔午饭，备注改成「和同事在楼下吃的」", &[("pomelo_write_entry", r#"{"action":"edit","note":"和同事在楼下吃的"}"#)]),
        main("edit-note-clear", "9 月 10 号房租那笔，把备注清空", &[("pomelo_write_entry", r#"{"action":"edit","note":""}"#)]),
        main("edit-currency", "9 月 15 号那笔 500 的收入记错币种了，应该是人民币", &[("pomelo_write_entry", r#"{"action":"edit","currency":"CNY"}"#)]),
        main("edit-title", "把「交开题报告」这个任务改名叫「交开题报告终稿」", &[("pomelo_write_task", r#"{"action":"edit","title":"交开题报告终稿"}"#)]),
        main("edit-task", "「背单词 List 5」加个说明：每天 50 个；开始日期写 10 月 15 日，截止改到 10 月 20 日", &[("pomelo_write_task", r#"{"action":"edit","start_date":"2026-10-15","due_date":"2026-10-20"}"#)]),
        main("edit-job", "甲公司那条投递：岗位改成高级产品经理，城市写上海，备注整段换成「内推，找小王」", &[("pomelo_write_job", r#"{"action":"edit","position":"高级产品经理","location":"上海","new_note":"内推，找小王"}"#)]),
        main("edit-trip", "东京五天那次出行改名叫「东京六天」，出发改到 10 月 25 日", &[("pomelo_write_trip", r#"{"action":"edit","name":"东京六天","depart_on":"2026-10-25"}"#)]),
        // files attached: the reads come preloaded, the write tools are loaded first
        with("pdf-scan", "样本.pdf", pdf(), "样本里扫描的那页中文，早上几点有列车驶过北面的山脊？站里的时钟慢了几分钟？", &[]),
        with("pdf-edit", "样本.pdf", pdf(), "把这份 PDF 的标题（文档属性里的）改成「海边观测记录」，再删掉第 3 页", &[("pdf_edit", "{}")]),
        with("docx-edit", "简历.docx", resume(), "把简历表格里 Figma 的程度改成熟练，「其他」这个标题改成「兴趣爱好」", &[("word_edit", "{}")]),
        with("xlsx-edit", "十月预算.xlsx", crate::youzi::drafts::tests::sample_xlsx(), "预算表里房租改成 3200", &[("excel_edit", "{}")]),
        with("md-edit", "周报.md", weekly(), "周报里「知识库」后面加上「和搜索」，下周那行去掉「搜索」，最后那段草稿删掉", &[("txt_edit", "{}")]),
        with("txt-edit", "备忘.txt", plain(), "第二段的周三改成周四，第三段后面加一段「第四段：周末休息。」", &[("txt_edit", "{}")]),
        // the 小窗: the page's module at hand, the others loaded
        Shot { page: Some(("jobs", "投递", Some("job"))), ..main("window", "这家现在走到哪一步了？备注加一句「HR 说下周给消息」>>顺便记一笔：午饭 35>>9 月份我一共花了多少？", &[("pomelo_write_job", r#"{"action":"edit"}"#), ("pomelo_write_entry", r#"{"action":"add"}"#), ("pomelo_finance", "{}")]) },
        Shot { page: Some(("notes", "", None)), ..main("window-schedule", "每天晚上十点提醒我写一条笔记，建成定时任务", &[("pomelo_schedule", r#"{"action":"add","every":"day"}"#)]) },
        // a 定时任务 and Worker
        Shot { scene: Scene::Scheduled, ..main("scheduled", "把我所有的求职投递和现在走到哪一步列成表，存成 Excel", &[("pomelo_jobs", "{}"), ("excel_create", "{}")]) },
        Shot { scene: Scene::Worker, files: vec![("样本.pdf", pdf()), ("周报.md", weekly())], ..main("worker", "核对这份 PDF 的文档属性（标题、作者、一共几页）和里面有没有批注，再说说周报里下周要做什么", &[("pdf_info", "{}"), ("pdf_annotations", "{}")]) },
        // tidied away: loaded again
        main("tidied", "每天晚上十点提醒我喝水，建成定时任务>>再建一个：每天早上八点提醒我吃维生素>>整理#再建一个定时任务：每周日晚上八点提醒我倒垃圾", &[("pomelo_schedule", r#"{"action":"add","every":"week"}"#)]),
        // a deck: Pomelo's own reader has the slides' words only; the chart's numbers and the notes are the engine's
        with("ppt-chart", "汇报.pptx", deck(), "这份 PPT 里的图表，每个采样位置的数值分别是多少？", &[("ppt_read", "{}")]),
        with("ppt-notes", "汇报.pptx", deck(), "哪一页的演讲者备注里提醒听众注意采样误差？那页讲什么？", &[]),
        Shot { long: true, ..with("ppt-long", "汇报.pptx", deck(), "这份 PPT 里哪几页提到了「含水率」？后续观测打算做什么？", &[]) },
    ]
}

/// A call has every argument of `want` (a JSON object; "{}": any).
fn carries(arguments: &str, want: &str) -> bool {
    let (Ok(have), Ok(want)) = (serde_json::from_str::<serde_json::Value>(arguments), serde_json::from_str::<serde_json::Value>(want)) else { return false };
    want.as_object().unwrap().iter().all(|(k, v)| have.get(k) == Some(v))
}

/// The calls it wanted that didn't come, and what it spent (AppState::init starts the month's meter anew).
fn run_shot(target: &Target, window: i64, dir: &std::path::Path, shot: Shot) -> (Vec<String>, f64) {
    use crate::youzi::assistants::seeker::{catalog, Point};
    use crate::youzi::{delegate, memory, talk};
    let here = dir.join(shot.key);
    std::fs::create_dir_all(&here).unwrap();
    let st = crate::AppState::init(crate::paths::DataPaths::new(here.clone()), &here, crate::youzi::Mode::Mock);
    st.youzi
        .with_db(|c| {
            for (group, text, layer) in [("偏好和口味", "不吃香菜", "pinned"), ("正在进行", "在准备 9 月的雅思考试", "pinned"), ("关于我", "养了一只猫，叫年糕", "pinned"), ("关于我", "去过京都、清迈和里斯本", "archive")] {
                memory::add(c, memory::group_named(c, group)?, text, layer, memory::By::me())?;
            }
            // two materials for the 简历题
            for (id, category, title, role, points) in [("m1", "项目", "柚子笔记", "独立开发", ["检索改进：按意思搜索，前 5 条命中率从 54% 提到 81%", "离线优先：全部数据存在本机 SQLite"]), ("m2", "工作", "示例证券", "研究部实习生", ["行业研究：整理研报", "数据分析：写脚本汇总行情"])] {
                let points = points.iter().enumerate().map(|(i, t)| Point { id: format!("{id}{i}"), text: t.to_string() }).collect();
                catalog::put(c, &catalog::Record { id: id.into(), category: category.into(), title: title.into(), role: role.into(), points, ..Default::default() })?;
            }
            Ok(())
        })
        .unwrap();
    // the same youzi.db by a connection of its own: the run, what it looked up and the files
    let youzi = crate::youzi::store::open(&here.join("youzi.db"), &here.join("backups")).unwrap();
    let mut ids = vec![];
    for (name, bytes) in &shot.files {
        let path = here.join(name);
        std::fs::write(&path, bytes).unwrap();
        let a = files::tests::add(&youzi, &here, name, bytes);
        files::remember_source(&youzi, a, &path).unwrap();
        ids.push(a);
    }
    let temp = shot.page.is_some();
    let session = match shot.scene {
        Scene::Chat if temp => talk::open_temp(&youzi, "side").unwrap(),
        Scene::Chat => talk::main_id(&youzi).unwrap(),
        _ => {
            youzi.execute("INSERT INTO sessions (title, title_source, kind) VALUES ('测试', 'user', 'work')", []).unwrap();
            youzi.last_insert_rowid()
        }
    };
    let read_only = shot.scene != Scene::Chat;
    let worker = shot.scene == Scene::Worker;
    let allowed: Vec<String> = data::MODULES.iter().map(|m| m.key.to_string()).chain([data::FIN_FLOW.to_string(), data::SEEKER.to_string()]).collect();
    let access = data::Access { cloud: true, cloud_allowed: allowed, ..Default::default() };
    let pomelo = made_up_db();
    // seed_more's trip needs a template, and the starting data has none
    crate::modules::packing::create_trip(&pomelo, serde_json::from_value(serde_json::json!({ "name": "东京五天", "departOn": "2026-10-24" })).unwrap(), None).unwrap();
    let mut h = TestHost::new(pomelo, access.clone());
    h.target = target.clone();
    h.files_dir = Some(here.join("files"));
    h.place = crate::youzi::fileundo::Place::test(&here);
    h.youzi = Some(youzi);
    h.state = Some(st);
    let keys = crate::youzi::cloud::KeyStore::memory();
    let before_all = spent();
    let mut ran: Vec<(String, String)> = vec![];
    let mut out = vec![];
    for (turn, ask) in shot.ask.split(">>").enumerate() {
        let p = h.youzi.as_ref().unwrap();
        let (tidied, q) = ask.strip_prefix("整理#").map_or((false, ask), |q| (true, q));
        if tidied {
            let last: i64 = p.query_row("SELECT max(id) FROM messages WHERE session_id = ?1", [session], |r| r.get(0)).unwrap();
            p.execute("INSERT INTO talk_segments (session_id, first_id, last_id, started_at, ended_at, state, topic, summary) SELECT ?1, min(id), max(id), min(created_at), max(created_at), 'done', '定时任务', '建了两个定时任务：每天 22:00 提醒喝水、每天 08:00 提醒吃维生素。' FROM messages WHERE session_id = ?1", [session]).unwrap();
            crate::youzi::store::pref_set(p, "talk.raw_from", &(last + 1)).unwrap();
        }
        let page = shot.page.and_then(|(module, page, kind)| {
            let id: i64 = h.pomelo.query_row("SELECT id FROM jobs WHERE company = '甲公司'", [], |r| r.get(0)).unwrap();
            let ctx = data::PageContext { module: module.into(), page: Some(page.into()).filter(|p: &String| !p.is_empty()), record: kind.map(|k| data::PageRef { kind: k.into(), id }), ..Default::default() };
            data::page_query(&h.pomelo, &access, data::tests::TODAY, &ctx).map(|q| (q, "{}".to_string()))
        });
        let b = begin_run_in(p, session, &[q.to_string()], "cloud:test", "Test", &Extras { greeting: memory::is_greeting(q), attachments: if turn == 0 { ids.clone() } else { vec![] }, page, ..Default::default() }).unwrap();
        let mut request = b.request;
        request.thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        request.effort = std::env::var("POMELO_EFFORT").ok();
        request.read_only = read_only;
        if worker {
            request.system = format!("{}\n\n{}", crate::youzi::prompts::FLOOR, delegate::worker_prompt(delegate::WORKER_PART));
        } else if read_only {
            let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
            request.system = format!("{}\n\n{}", request.system, crate::youzi::schedule::note("投递整理", &rule, &format!("{} 09:00", data::tests::TODAY)));
        }
        // from here as generate.rs
        let materials = skills::files::materials(&request.sources);
        let editable = skills::toolbox::editable(p, None, &request.sources, None, None);
        let has = |engine: &str| skills::toolbox::of_engine(&editable, engine).next().is_some();
        let any = |fits: fn(&str) -> bool| materials.iter().any(|m| fits(&skills::files::ext_of(&m.name)));
        let (table, doc, slides) = (any(crate::youzi::office::is_table), any(crate::youzi::office::is_doc), any(crate::youzi::office::is_slides));
        let ctx = skills::Ctx { files: !materials.is_empty(), kb: false, text: has("txt"), pdf: offers_pdf(read_only, worker, false, &materials), tables: table, docs: has("word") || doc, slides };
        let attachment_engines = [("pdf", any(|e| e == "pdf")), ("word", doc), ("excel", table), ("ppt", slides), ("txt", has("txt"))].into_iter().filter(|(_, on)| *on).map(|(e, _)| e.to_string()).collect();
        let loaded = load::restored(request.loads.iter().map(|(_, r)| r.clone()));
        let (ticked, memo_groups) = session_tools(p, session).unwrap();
        let before = loaded.names.join("、");
        let situation = Situation { ctx, unattended: worker, memo_groups, ticked, temp, page: request.page.as_ref().and_then(|p| p.module.clone()), attachment_engines, loaded, ..Default::default() };
        let mut plan = tools::offer(p, skills::Env { mode: crate::youzi::Mode::Mock, keys: &keys }, &access, shot.scene, &situation).unwrap();
        tools::with_writing(&mut plan, &h.pomelo, &access, data::tests::TODAY, shot.scene);
        let all = [plan.tools.clone(), plan.deferred.clone()].concat();
        let notes = ["txt", "word", "ppt", "excel", "pdf"].map(|e| skills::toolbox::engine_note(&all, e, &editable)).into_iter().chain([skills::files::images_note(p, h.files_dir.as_ref().unwrap(), &materials)]);
        let skilled = [plan.skilled.clone()].into_iter().chain(notes).filter(|n| !n.is_empty()).collect::<Vec<_>>().join("\n");
        request.data = [data::instructions(data::tests::TODAY, &access, plan.verify), plan.writing.clone(), skilled].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        if memory::is_greeting(q) {
            (plan.tools, plan.deferred, request.data) = (vec![], vec![], String::new());
        }
        request.with_lookups(|q| access.may_send(q));
        request.with_page(|q| access.may_send(q));
        let (prompt, sent) = if shot.long {
            let (directory, picked) = skills::files::excerpts(p, &request.prompt, &request.sources, 400).unwrap();
            (reading::prompt(&skills::files::long_prompt(&request.prompt, &directory), &picked), picked)
        } else {
            (reading::prompt(&request.prompt, &request.sources), request.sources.clone())
        };
        let messages = request.messages_with(0, &prompt);
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        (h.requests, h.content, h.reasoning, h.draft, h.looked) = (vec![], String::new(), String::new(), None, 0);
        h.recorded.borrow_mut().clear();
        (h.run_id, h.question, h.materials, h.editable, h.sources) = (b.run_id, q.into(), materials, editable, Sources::of_material(&sent));
        let proposed = h.proposals.len();
        let t = std::time::Instant::now();
        let counter = Counter::for_target(&h.target);
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &request, messages, window, used));
        println!("\n==================== [{}{}] {q}  ({:.1}s, {} requests, {r:?})", shot.key, if tidied { " · 整理后" } else { "" }, t.elapsed().as_secs_f64(), h.requests.len());
        println!("  tools {}, restored [{before}], preloaded [{}]", plan.tools.len(), plan.preloaded.names.join("、"));
        let p = h.youzi.as_ref().unwrap();
        let mut did = false;
        for (position, round, call, a) in h.recorded.borrow().iter() {
            if !tools::kept(&call.name, &a.state) {
                continue; // as host.rs `record`
            }
            did |= matches!(a.state.as_str(), "ok" | "done") && tools::effect(&call.name) != Some(tools::Effect::Read);
            data::save_query(p, b.run_id, *position, *round, call, a).unwrap();
            if call.id == load::PRELOAD_CALL {
                continue;
            }
            println!("  [{round}] {} {} → {} ({})", call.name, short(&call.arguments, 400), a.label, a.state);
            if !matches!(a.state.as_str(), "ok" | "done" | load::STATE) || std::env::var("POMELO_SHOW").as_deref() == Ok("1") {
                println!("      {}", short(&a.result, 600));
            }
            if matches!(a.state.as_str(), "ok" | "done") {
                ran.push((call.name.clone(), call.arguments.clone()));
            }
        }
        if shot.each && !did {
            out.push(format!("[{}] {q}: nothing done in this turn", shot.key));
        }
        if memory::is_greeting(q) && !h.recorded.borrow().is_empty() {
            out.push(format!("[{}] a greeting called a tool", shot.key));
        }
        for c in h.proposals[proposed..].iter().flat_map(|p| &p.choices) {
            let fields: Vec<String> = c.fields.iter().map(|f| match &f.before { Some(b) => format!("{} {b} → {}", f.label, f.after), None => format!("{} {}", f.label, f.after) }).collect();
            println!("  ▸ 卡片：{}  [{}]", c.title, fields.join("；"));
        }
        if let Some(draft) = h.draft.take() {
            let landed = crate::youzi::drafts::land(p, &h.place, &draft).unwrap();
            // held for a click (mock mode, outside its folders): written as 写入文件 does
            let card = match landed {
                Some(c) if c.state == "written" => Some(c),
                _ if work::edit_of(p, b.run_id).unwrap().is_some() => match write_engine_card(p, b.run_id, &here) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        println!("  ✗ write failed: {e}");
                        None
                    }
                },
                _ => None,
            };
            if let Some(c) = card {
                println!("  ▸ 文件：{} {} ({})", c.kind, c.path, c.state);
                if crate::youzi::drafts::fits_text(&c.path) {
                    println!("{}", std::fs::read_to_string(&c.path).unwrap_or_default());
                } else if crate::youzi::drafts::fits_word(&c.path) {
                    println!("{}", docx_text(&c.path));
                } else if crate::youzi::drafts::fits_excel(&c.path) {
                    println!("{}", table_text(&c.path));
                }
            }
        }
        println!("--- answer\n{}", h.content.trim());
        if h.content.trim().is_empty() {
            let tail: String = h.reasoning.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect();
            println!("(empty; the end of its thinking: {tail})");
            out.push(format!("[{}] {q}: an empty answer", shot.key));
        }
        finish(p, b.run_id, b.reply_id, &Outcome { content: h.content.clone(), state: "completed", ..Default::default() }).unwrap();
        if let Err(e) = r {
            out.push(format!("[{}] {q}: {e}", shot.key));
        }
    }
    for (tool, args) in shot.want {
        if !ran.iter().any(|(n, a)| n == tool && carries(a, args)) {
            out.push(format!("[{}] no {tool} {args}", shot.key));
        }
    }
    (out, spent() - before_all)
}

#[test]
#[ignore = "real cloud model: ask first"]
fn real_scenes() {
    let Some((target, window)) = cloud_target() else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    let pick = std::env::var("POMELO_SCENE").unwrap_or_else(|_| "all".into());
    let dir = crate::db::tests::temp_dir("real-scenes");
    let (mut left, mut usd) = (vec![], 0.0);
    for shot in shots() {
        if pick == "all" || pick.split(',').any(|p| p == shot.key) {
            let (missed, cost) = run_shot(&target, window, &dir, shot);
            left.extend(missed);
            usd += cost;
        }
    }
    println!("\n花费 ${usd:.4}");
    assert!(left.is_empty(), "{left:#?}");
}
