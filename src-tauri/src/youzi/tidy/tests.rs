use super::*;
use crate::youzi::embed::mock_vector;
use crate::youzi::recall;
use crate::youzi::store::tests::memory_db;

/// The mock embedding model's space for the main conversation's chunks.
pub(crate) fn mock_space() -> Space {
    Space::of(&crate::youzi::catalog::preview().embedding.remove(0), CHUNKS)
}

/// A message at `at` (UTC ISO).
pub(crate) fn say(c: &Connection, session: i64, role: &str, text: &str, at: &str) -> i64 {
    c.execute("INSERT INTO messages (session_id, role, content, state, created_at) VALUES (?1, ?2, ?3, 'complete', ?4)", params![session, role, text, at]).unwrap();
    c.last_insert_rowid()
}

fn at(day: u32, hour: u32, minute: u32) -> String {
    // 2026-10-<day> (UTC); November once past 31
    let (m, d) = if day > 31 { (11, day - 31) } else { (10, day) };
    format!("2026-{m:02}-{d:02}T{hour:02}:{minute:02}:00.000Z")
}

fn states(c: &Connection, session: i64) -> Vec<String> {
    segments(c, session).unwrap().into_iter().map(|s| s.state).collect()
}

/// Every job done with the mock model's replies.
fn do_jobs(c: &Connection, session: i64, now: &str) -> usize {
    let mut n = 0;
    loop {
        let jobs = jobs(c, session, now).unwrap();
        if jobs.is_empty() {
            return n;
        }
        for j in &jobs {
            let (system, user) = request(j, &Parts::default());
            save(c, session, j, Ok(mock_reply(&system, &user))).unwrap();
            n += 1;
        }
    }
}

#[test]
fn segments_close_on_gaps_and_size() {
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    say(&c, s, "user", "早上好", &at(1, 1, 0));
    say(&c, s, "assistant", "早", &at(1, 1, 1));
    sync(&c, s, &at(1, 1, 5)).unwrap();
    assert_eq!(states(&c, s), ["open"]);
    // 30 minutes later with nothing said: closed
    sync(&c, s, &at(1, 1, 40)).unwrap();
    assert_eq!(states(&c, s), ["closed"]);
    // a gap starts another; one past SEGMENT_TOKENS closes at its reply, not at the question
    say(&c, s, "user", "下午聊聊", &at(1, 6, 0));
    say(&c, s, "assistant", &"很长的回答。".repeat(3000), &at(1, 6, 2));
    say(&c, s, "user", "接着说", &at(1, 6, 3));
    sync(&c, s, &at(1, 6, 4)).unwrap();
    assert_eq!(states(&c, s), ["closed", "closed", "open"]);
    let all = segments(&c, s).unwrap();
    assert_eq!((all[1].first_id, all[1].last_id, all[2].first_id), (3, 4, 5));
    // the same messages again change nothing; one still being written waits
    c.execute("INSERT INTO messages (session_id, role, content, state, created_at) VALUES (?1, 'assistant', '', 'streaming', ?2)", params![s, at(1, 6, 5)]).unwrap();
    sync(&c, s, &at(1, 6, 5)).unwrap();
    assert_eq!(segments(&c, s).unwrap().len(), 3);
}

/// 2.0 review: in a window too small for RAW beside the rest, the recent text starts later (at a done segment), so what
/// doesn't fit is summarised and recalled, never dropped by `fit`; recall looks before the same start, and the start
/// stays where it moved.
#[test]
fn a_small_window_moves_the_recent_text_instead_of_dropping_it() {
    use crate::youzi::context::{self, raw_budget, recent_from, Counter, Sizes, MIN_RAW, TOOLS_ROOM};
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    // ten talks of six long messages, hours apart: about 30K tokens, within RAW
    for g in 0..10 {
        for i in 0..6 {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            say(&c, s, role, &format!("第 {g} 段第 {i} 句：{}", "字".repeat(490)), &at(1 + g, 1, i));
        }
    }
    let now = at(20, 0, 0);
    sync(&c, s, &now).unwrap();
    do_jobs(&c, s, &now);
    assert!(states(&c, s).iter().all(|x| x == "done"));
    assert_eq!((raw_budget(None, 0), raw_budget(Some(1_000_000), 3000)), (RAW, RAW));
    assert_eq!(raw_budget(Some(16_384), 3000), MIN_RAW);
    assert_eq!(recent_from(&c, s, "问", None).unwrap(), 0);
    // a 64K window: later, at a done segment's start, with what follows within its budget
    let window = 65_536;
    let from = recent_from(&c, s, "问", Some(window)).unwrap();
    assert!(from > 0);
    assert!(segments(&c, s).unwrap().iter().any(|g| g.last_id + 1 == from && g.state == "done"));
    let after: i64 = lines(&c, s, from - 1, i64::MAX).unwrap().iter().map(|l| estimate(&l.text)).sum();
    assert!(after <= raw_budget(Some(window), 0), "{after}");
    // the request: the summaries before it, recall before the same start, and all of it fits beside the tools
    let (_, turns) = context::turns_from(&c, s, from).unwrap();
    let req = context::request_at(&c, s, &turns, "问", Some(from)).unwrap();
    assert_eq!(req.main_from, Some(from));
    assert!(req.summary.as_deref().is_some_and(|t| t.contains("模拟摘要")));
    let sizes = tauri::async_runtime::block_on(Sizes::of(&req, &Counter::for_target(&crate::youzi::provider::Target::Mock { thinking: false, bill: None })));
    let room = window - TOOLS_ROOM - context::reserve(window);
    assert_eq!(context::select(&sizes, room).map(|x| x.dropped), Some(0));
    // it stays where it moved (the cached prefix holds), a bigger window too
    assert_eq!(recent_from(&c, s, "问", Some(window)).unwrap(), from);
    assert_eq!(recent_from(&c, s, "问", Some(1_000_000)).unwrap(), from);
}

#[test]
fn summaries_parse_and_give_up_after_three_failures() {
    assert_eq!(parse_summary("话题：雅思口语计划安排\n聊了目标"), ("雅思口语计划安排".into(), "聊了目标".into()));
    assert_eq!(parse_summary("**话题：「搬家」**\n要搬"), ("搬家".into(), "要搬".into()));
    assert_eq!(parse_summary("只有正文"), (String::new(), "只有正文".into()));
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    say(&c, s, "user", "你好", &at(1, 1, 0));
    sync(&c, s, &at(1, 3, 0)).unwrap();
    let id = segments(&c, s).unwrap()[0].id;
    for _ in 0..2 {
        assert!(save_summary(&c, id, "话题：空摘要").is_err());
    }
    assert_eq!(states(&c, s), ["closed"]);
    assert!(save_summary(&c, id, " ").is_err());
    assert_eq!(states(&c, s), ["done"]);
    assert!(jobs(&c, s, &at(1, 3, 0)).unwrap().is_empty());
    say(&c, s, "user", &"新消息".repeat(20), &at(2, 1, 0));
    assert_eq!(raw_from(&c, s, 1).unwrap(), 2);
    assert!(earlier(&c, s, 2).unwrap().text().unwrap().contains("Elen：你好"));
    assert!(jobs(&c, s, &at(30, 3, 0)).unwrap().is_empty());
    let old = Job::Week { period: "2026-09-28".into(), had: None, ids: vec![id], text: String::new() };
    save_fold(&c, s, &old, "旧版本合并的摘要").unwrap();
    assert!(earlier(&c, s, 2).unwrap().text().unwrap().contains("Elen：你好"));
}

#[test]
fn t3_cut_folds_leave_old_digests_and_sources() {
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    say(&c, s, "user", "原文", &at(1, 1, 0));
    sync(&c, s, &at(1, 3, 0)).unwrap();
    let seg = segments(&c, s).unwrap()[0].id;
    save_summary(&c, seg, "话题：原文\n旧摘要").unwrap();
    let job = Job::Week { period: "2026-09-28".into(), had: None, ids: vec![], text: "先前摘要".into() };
    save_fold(&c, s, &job, "先前的周摘要").unwrap();
    let week = digest(&c, s, "week", "2026-09-28").unwrap().unwrap();
    let target = Target::Mock { thinking: false, bill: None };
    let cut = Job::Week { period: "2026-09-28".into(), had: Some(week.1.clone()), ids: vec![seg], text: "T3截断测试".into() };
    let r = tauri::async_runtime::block_on(write(&target, Options::default(), &cut, &Parts::default()));
    assert!(save(&c, s, &cut, r).is_err());
    assert_eq!(digest(&c, s, "week", "2026-09-28").unwrap(), Some(week.clone()));
    assert_eq!(c.query_row("SELECT digest_id FROM talk_segments WHERE id = ?1", [seg], |r| r.get::<_, Option<i64>>(0)).unwrap(), None);
    let previous = Job::Month { period: "2026-10".into(), had: None, ids: vec![], text: "旧的月摘要".into() };
    save_fold(&c, s, &previous, "先前的月摘要").unwrap();
    let cut = Job::Month { period: "2026-10".into(), had: Some("先前的月摘要".into()), ids: vec![week.0], text: "T3截断测试".into() };
    let r = tauri::async_runtime::block_on(write(&target, Options::default(), &cut, &Parts::default()));
    assert!(save(&c, s, &cut, r).is_err());
    assert_eq!(digest(&c, s, "month", "2026-10").unwrap().unwrap().1, "先前的月摘要");
    assert_eq!(c.query_row("SELECT month_id FROM talk_digests WHERE id = ?1", [week.0], |r| r.get::<_, Option<i64>>(0)).unwrap(), None);
}

#[test]
fn the_recent_text_moves_only_past_its_slack_to_a_done_segment() {
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    for day in 1..=4 {
        say(&c, s, "user", &"问".repeat(400), &at(day, 1, 0));
        say(&c, s, "assistant", &"答".repeat(400), &at(day, 1, 1));
    }
    sync(&c, s, &at(4, 5, 0)).unwrap();
    // under 1.25× the budget: stays at the start
    assert_eq!(raw_from(&c, s, 3000).unwrap(), 0);
    // over it, but no segment done yet: stays
    assert_eq!(raw_from(&c, s, 1000).unwrap(), 0);
    do_jobs(&c, s, &at(4, 5, 0));
    // now to the first message after a done segment that leaves at most the budget
    let from = raw_from(&c, s, 1000).unwrap();
    assert_eq!(from, 7);
    assert_eq!(raw_start(&c, s).unwrap(), 7);
    // what came before is in the summaries
    let e = earlier(&c, s, from).unwrap();
    assert_eq!((e.items.len(), e.dropped), (3, 0));
    assert!(e.text().unwrap().starts_with(EARLIER_HEAD));
}

#[test]
fn pieces_keep_who_said_it_and_stay_short() {
    let l = |id: i64, role: &str, text: &str| Line { id, role: role.into(), text: text.into(), at: String::new() };
    let long = format!("{}。{}", "甲".repeat(100), "乙".repeat(300));
    let p = pieces(&[l(1, "user", "短的一句。"), l(2, "assistant", &long)]);
    assert_eq!(p[0], (1, "Elen：短的一句。".to_string()));
    assert!(p[1..].iter().all(|(id, t)| *id == 2 && t.starts_with("柚子：") && t.chars().count() <= PIECE + 3));
    assert_eq!(p.iter().skip(1).map(|x| x.1.trim_start_matches("柚子：")).collect::<String>(), long);
}

/// The 30-day script (mock model, vectors and rerank): every segment summarised, weeks folded, an early sentence
/// recalled for a late question.
#[test]
fn thirty_days_are_summarised_folded_and_recalled() {
    let c = memory_db();
    let search = crate::search::store::tests::memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    let topics = ["今天读了《小王子》第三章", "周末想去西湖边骑车", "最近在学做番茄炒蛋", "公司周会讲了新项目", "晚上练了半小时吉他"];
    let mut ielts = 0;
    for day in 1..=30u32 {
        let (q, a) = match day {
            2 => ("我的雅思目标是总分 7 分，口语至少 6.5。".to_string(), "记住了：总分 7，口语 6.5。".to_string()),
            12 => ("雅思目标改一下，总分要 7.5 了。".to_string(), "好，改成 7.5。".to_string()),
            _ => (format!("{}。", topics[day as usize % topics.len()]), "听起来不错。".to_string()),
        };
        let id = say(&c, s, "user", &q, &at(day, 2, 0));
        if day == 2 {
            ielts = id;
        }
        say(&c, s, "assistant", &a, &at(day, 2, 1));
        // the next morning: in step, summarised, the recent text a few days long, folded
        let now = at(day, 23, 0);
        sync(&c, s, &now).unwrap();
        do_jobs(&c, s, &now);
        raw_from(&c, s, 60).unwrap();
        do_jobs(&c, s, &now);
    }
    let all = segments(&c, s).unwrap();
    assert_eq!(all.len(), 30);
    assert!(all.iter().all(|x| x.state == "done" && !x.summary.is_empty() && !x.topic.is_empty()), "{all:?}");
    assert!(all[1].summary.contains("雅思目标是总分 7 分"));
    // weeks: every done segment over 7 days old and before the recent text went into its week
    let from = raw_start(&c, s).unwrap();
    let digest_of = |id: i64| c.query_row("SELECT digest_id FROM talk_segments WHERE id = ?1", [id], |r| r.get::<_, Option<i64>>(0)).unwrap();
    let folded: Vec<bool> = all.iter().map(|x| digest_of(x.id).is_some()).collect();
    let weeks: i64 = c.query_row("SELECT count(*) FROM talk_digests WHERE level = 'week'", [], |r| r.get(0)).unwrap();
    assert!(weeks >= 3, "{weeks}");
    assert!(folded[..15].iter().all(|f| *f) && all.iter().filter(|x| x.last_id >= from).all(|x| digest_of(x.id).is_none()));
    let week_of_2: String = c.query_row("SELECT d.content FROM talk_digests d JOIN talk_segments g ON g.digest_id = d.id WHERE g.id = ?1", [all[1].id], |r| r.get(0)).unwrap();
    assert!(week_of_2.starts_with("模拟周摘要") && week_of_2.contains("雅思目标是总分 7 分"), "{week_of_2}");
    // months come only after 12 weeks
    assert_eq!(c.query_row("SELECT count(*) FROM talk_digests WHERE level = 'month'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let later = "2027-01-20T02:00:00.000Z";
    do_jobs(&c, s, later);
    assert!(c.query_row("SELECT count(*) FROM talk_digests WHERE level = 'month'", [], |r| r.get::<_, i64>(0)).unwrap() >= 1);
    let e = earlier(&c, s, from).unwrap();
    assert!(e.items[0].0.contains("10 月") && e.items[0].1.starts_with("模拟月摘要"), "{:?}", e.items);
    // chunks, then a late question recalls the early sentence
    for seg in unchunked(&c, &search, s, &mock_space()).unwrap() {
        let ps = pieces(&lines(&c, s, seg.first_id - 1, seg.last_id).unwrap());
        let vs: Vec<Vec<f32>> = ps.iter().map(|p| mock_vector(&p.1)).collect();
        save_chunks(&search, seg.id, &mock_space(), &ps, &vs).unwrap();
    }
    assert!(unchunked(&c, &search, s, &mock_space()).unwrap().is_empty());
    let chunks = recall::chunks(&search, &mock_space(), from).unwrap();
    assert!(chunks.iter().all(|x| x.message < from));
    // another dimension or other chunk rules: not made yet
    assert!(recall::chunks(&search, &Space { chunks: CHUNKS + 1, ..mock_space() }, from).unwrap().is_empty());
    assert_eq!(unchunked(&c, &search, s, &Space { dimension: 1024, ..mock_space() }).unwrap().len(), unchunked(&c, &search, s, &Space::default()).unwrap().len());
    let question = "我当初定的雅思目标总分是多少来着？";
    let q = mock_vector(question);
    let pool = recall::pool(&q, &chunks);
    let scores: Vec<f32> = pool.iter().map(|i| crate::youzi::embed::cosine(&q, &mock_vector(&chunks[*i].text)).max(0.0)).collect();
    let picked = crate::youzi::rerank::order(&pool, &scores, recall::KEEP);
    let found = recall::around(&c, &chunks, &picked).unwrap();
    let hit = found.iter().find(|r| r.message_id == Some(ielts)).expect("the early sentence");
    assert!(hit.text.contains("Elen：我的雅思目标是总分 7 分") && hit.text.contains("柚子：记住了"), "{hit:?}");
    assert_eq!(hit.segment_id, Some(all[1].id));
    assert!(recall::block(&found).starts_with(recall::HEAD));
    // what the reply keeps for its 「想起了」 line
    c.execute("INSERT INTO runs (session_id, model, model_name, state) VALUES (?1, 'mock', 'mock', 'completed')", [s]).unwrap();
    let run = c.last_insert_rowid();
    recall::record(&c, run, &found, None).unwrap();
    assert_eq!(recall::of_run(&c, run).unwrap(), (found, None));
    // the calendar's days
    assert_eq!(recall::days(&c, "2026-10").unwrap().len(), 30);
    assert_eq!(recall::first_of(&c, "2026-10-31").unwrap(), None);
}

#[test]
fn the_whole_shows_every_block() {
    let c = memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    // a path, as replies make it (context::request reads the shown path)
    let q = say(&c, s, "user", "你好", &at(1, 1, 0));
    let a = say(&c, s, "assistant", "你好呀", &at(1, 1, 1));
    c.execute("UPDATE messages SET parent_id = ?1 WHERE id = ?2", [q, a]).unwrap();
    let g = crate::youzi::memory::groups(&c).unwrap()[0].id;
    crate::youzi::memory::add(&c, g, "我在准备雅思", "pinned", crate::youzi::memory::By::me()).unwrap();
    let w = whole(&c, None).unwrap();
    assert_eq!(w.blocks.iter().map(|b| (b.key, b.label.as_deref())).collect::<Vec<_>>(), [("system", None), ("prompt", Some(MEMORY_LABEL)), ("earlier", None), ("raw", None), ("recalled", None)]);
    assert_eq!(w.blocks[3].count, 2);
    assert!(w.blocks[0].tokens > 0 && w.blocks[2].text.is_empty());
    // the blocks are what sending puts together (context::request): the 记忆本 included
    let (_, turns) = crate::youzi::context::turns_of(&c, s).unwrap();
    let req = crate::youzi::context::request(&c, s, &turns, "").unwrap();
    assert_eq!((w.blocks[0].text.as_str(), w.blocks[1].text.as_str()), (req.system.as_str(), req.memory.as_str()));
    assert!(w.blocks[1].text.contains("我在准备雅思") && w.blocks[3].text.contains("你好呀"));
    // a 子对话 (2.0 P8): its own system message and text, the 记忆本 only with 读记忆; the main one isn't one
    let side = crate::youzi::library::create(&c, "口语", "像雅思考官那样问我。", None).unwrap();
    say(&c, side, "user", "Part 1 开始", &at(1, 2, 0));
    let w = whole(&c, Some(side)).unwrap();
    assert!(w.blocks[0].text.contains("像雅思考官那样问我。") && w.blocks[3].text.contains("Part 1 开始") && !w.blocks[3].text.contains("你好呀"), "{w:?}");
    assert!(w.blocks[1].text.is_empty());
    let on = crate::youzi::library::Setup { memo_read: true, ..Default::default() };
    crate::youzi::library::set_setup(&c, side, &on).unwrap();
    assert!(whole(&c, Some(side)).unwrap().blocks[1].text.contains("我在准备雅思"));
    assert!(whole(&c, Some(s)).is_err());
    // the rules-and-tools block counts the definitions as well as its text
    let r = rules("查数据的说明".into(), &["pomelo_todo".into()], 500);
    assert!(r.tokens > 500 && r.text.contains("pomelo_todo") && r.label.as_deref() == Some(RULES_LABEL));
}

#[test]
fn a_thinking_summary_gets_room_for_a_strong_level() {
    // Haiku 5.5 at max thinks 9K+ tokens over one segment: 8K (context::think_room) left it no text
    assert_eq!(room(1_000_000), 32_000);
    assert_eq!(room(16_384), 4096);
    assert!(room(1_000_000) > crate::youzi::context::think_room(1_000_000));
}
