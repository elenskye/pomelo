use super::*;
use crate::youzi::provider::Msg;
use crate::youzi::store::tests::memory_db;

mod scenes;

fn reply(c: &Connection, b: &Begun, text: &str) {
    finish(c, b.run_id, b.reply_id, &Outcome { content: text.into(), state: "completed", ..Default::default() }).unwrap();
}

/// The listed conversations' titles, newest first.
fn listed_titles(c: &Connection) -> Vec<String> {
    let mut st = c.prepare(concat!("SELECT title FROM sessions WHERE id NOT IN ", crate::youzi::library::unlisted!(), " ORDER BY updated_at DESC, id DESC")).unwrap();
    st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// One slot per conversation: others write beside it; the models in use are known.
#[test]
fn a_slot_per_conversation() {
    let runs = Runs::default();
    let job = |run_id| Arc::new(Shared { run_id, reply_id: run_id, session_id: 0, main: false, buf: Mutex::default(), done: Arc::default(), channel: Channel::new(|_| Ok(())), reading: Mutex::default(), queued: AtomicBool::new(false), ask: Default::default(), draft: Mutex::new(crate::youzi::drafts::Draft::new(run_id)) });
    runs.occupy(1, 10, "cloud:claude", job(1));
    runs.occupy(2, 20, "cloud:deepseek-flash", job(2));
    assert!(runs.busy_in(10) && runs.busy_in(20) && !runs.busy_in(30));
    assert!(runs.using("cloud:deepseek-flash") && runs.using("cloud:claude") && !runs.using("cloud:deepseek"));
    assert_eq!(runs.list().iter().map(|a| (a.run, a.session, a.kind, a.queued)).collect::<Vec<_>>(), [(1, 10, "reply", false), (2, 20, "reply", false)]);
    runs.release(2);
    assert!(!runs.using("cloud:deepseek-flash") && runs.holds(1) && !runs.holds(2));
    assert!(runs.take(1).is_some() && !runs.busy());
}

/// Without the cache marks (a 子对话's history has them, as the main conversation's).
fn uncached(m: Vec<Msg>) -> Vec<Msg> {
    m.into_iter().map(|m| Msg { cache: false, ..m }).collect()
}

#[test]
fn titles() {
    assert_eq!(auto_title("\n\n  你好   世界 \n第二行"), "你好 世界");
    assert_eq!(auto_title("   "), NEW_TITLE);
    let long = "字".repeat(50);
    assert_eq!(auto_title(&long), format!("{}…", "字".repeat(40)));
}

#[test]
fn send_builds_the_path_and_history() {
    let c = memory_db();
    let b1 = begin_run(&c, None, "第一问\n细节", "local:qwen14b", "Qwen3 14B").unwrap();
    assert_eq!(uncached(b1.request.messages()), [Msg::new("user", "第一问\n细节")]);
    let p = path(&c, b1.session_id).unwrap();
    assert_eq!((p.len(), p[1].state.as_str(), p[1].model.as_deref()), (2, "streaming", Some("Qwen3 14B")));
    assert_eq!(p[0].model, None);
    reply(&c, &b1, "第一答");
    let b2 = begin_run(&c, Some(b1.session_id), "第二问", "cloud:deepseek-flash", "DeepSeek Flash").unwrap();
    assert_eq!(uncached(b2.request.messages()), [Msg::new("user", "第一问\n细节"), Msg::new("assistant", "第一答"), Msg::new("user", "第二问")]);
    let ids: Vec<i64> = path(&c, b1.session_id).unwrap().iter().map(|m| m.id).collect();
    assert_eq!(ids, [b1.user_id, b1.reply_id, b2.user_id, b2.reply_id]);
    assert_eq!(listed_titles(&c), [NEW_TITLE, ""]); // the 子对话, then the main conversation
}

/// What went into a card is told to the next request as the app saves it (host.rs `record`): the call, its result, and
/// what I did with it; a version replaced since says so; none of it shows as 「查了」.
#[test]
fn proposals_go_again_with_what_became_of_them() {
    let c = memory_db();
    let entry = |note: &str| act::Proposal {
        tool: act::ADD_ENTRY.into(),
        module: "finance".into(),
        label: "记一笔收支".into(),
        choices: vec![act::Choice { title: note.into(), fields: vec![act::Field { label: "备注".into(), before: None, after: note.into(), long: false }], op: act::Op::AddWork { module: "books".into(), patch: serde_json::json!({ "title": note }) } }],
        more: 0,
        note: None,
    };
    let save = |run: i64, at: usize, args: serde_json::Value, a: data::Answer| {
        let call = ToolCall { id: format!("c{at}"), name: "pomelo_write_entry".into(), arguments: args.to_string() };
        assert!(tools::kept(&call.name, a.state) && tools::silent(&call.name, a.state) && tools::acted(&call.name, a.state));
        data::save_query(&c, run, at, 1, &call, &Query::of(&a)).unwrap();
    };
    let b1 = begin_run(&c, None, "午饭 35，打车 18", "local:x", "X").unwrap();
    for (i, note) in ["午饭", "打车"].into_iter().enumerate() {
        let p = entry(note);
        let n = act::add(&c, b1.run_id, &p).unwrap();
        save(b1.run_id, i, serde_json::json!({ "action": "add", "note": note }), act::answer(act::ADD_ENTRY, Ok((&act::card::reference(b1.run_id, n as i64 - 1), n, &p)), false));
    }
    // no words of its own: what it did is still told
    finish(&c, b1.run_id, b1.reply_id, &Outcome { state: "completed", ..Default::default() }).unwrap();
    let b2 = begin_run(&c, Some(b1.session_id), "午饭写成和同事的午饭", "local:x", "X").unwrap();
    let (first, p) = (act::card::reference(b1.run_id, 0), entry("和同事的午饭"));
    act::card::replace(&c, b1.run_id, 0, &p).unwrap();
    save(b2.run_id, 0, serde_json::json!({ "action": "add", "note": "和同事的午饭", "replace": first }), act::answer(act::ADD_ENTRY, Ok((&first, 1, &p)), true));
    reply(&c, &b2, "换好了");
    assert_eq!(data::lookups_of(&c, b1.run_id).unwrap(), []);
    // confirmed with 打车 left out
    c.execute("UPDATE cards SET state = 'confirmed' WHERE run_id = ?1", [b1.run_id]).unwrap();
    c.execute("UPDATE card_items SET checked = position = 0, record_id = CASE position WHEN 0 THEN 5 END WHERE run_id = ?1", [b1.run_id]).unwrap();
    let sent = |cloud_allowed: &[&str]| {
        let mut r = begin_run(&c, Some(b1.session_id), "记进去了吗", "local:x", "X").unwrap().request;
        let access = data::Access { cloud: true, cloud_allowed: cloud_allowed.iter().map(|x| x.to_string()).collect(), ..Default::default() };
        r.with_lookups(|q| access.may_send(q));
        r.messages_with(0, "记进去了吗").into_iter().filter(|m| m.role == "tool").map(|m| m.content).collect::<Vec<_>>()
    };
    // the 收支 part alone may be sent (资产 isn't by default)
    let told = sent(&[data::FIN_FLOW]);
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told[0].starts_with("已放进确认卡片") && told[0].ends_with("后来：被你后来重新提议的换掉了，这一版没写。"), "{}", told[0]);
    assert!(told[1].ends_with("后来：Elen 确认卡片时没勾，没写。"), "{}", told[1]);
    assert!(told[2].starts_with("已把卡片里编号") && told[2].ends_with("后来：Elen 点了确认，当时写进去了。"), "{}", told[2]);
    assert_eq!(sent(&[data::FIN_ASSETS]), Vec::<String>::new());
    // one result with several items: each by its 编号
    use act::card::{told as say, Fate};
    assert_eq!(say(&[("1-1".into(), Fate::Unticked), ("1-2".into(), Fate::Written), ("1-3".into(), Fate::Written)]), "后来：编号 1-2、1-3 Elen 点了确认，当时写进去了；编号 1-1 Elen 确认卡片时没勾，没写。");
    assert_eq!(say(&[("1-1".into(), Fate::Waiting)]), "");
}

/// 「《巴比伦塔》是特德·姜写的」 after a reply whose card got the wrong author: the earlier pending card
/// is listed for the model, and its item is replaced in place (refine R4).
#[test]
fn a_follow_up_changes_the_earlier_replys_pending_card() {
    let c = memory_db();
    let b1 = begin_run(&c, None, "读完了《巴比伦塔》三星", "local:x", "X").unwrap();
    let book = |creator: &str| act::Proposal {
        tool: act::ADD_WORK.into(),
        module: "books".into(),
        label: "新书".into(),
        choices: vec![act::Choice { title: "巴比伦塔".into(), fields: vec![act::Field { label: "作者".into(), before: None, after: creator.into(), long: false }], op: act::Op::AddWork { module: "books".into(), patch: serde_json::json!({ "title": "巴比伦塔", "creator": creator }) } }],
        more: 0,
        note: None,
    };
    act::add(&c, b1.run_id, &book("Moses Maimonides")).unwrap();
    reply(&c, &b1, "放进卡片了");
    let b2 = begin_run(&c, Some(b1.session_id), "《巴比伦塔》是特德·姜写的", "local:x", "X").unwrap();
    let runs = earlier_runs(&c, b2.run_id).unwrap();
    assert_eq!(runs, [b1.run_id]);
    let listed = act::card::pending_text(&c, &runs, |_| true).unwrap();
    let system = format!("今天是 2026-10-14\n{listed}");
    let calls = data::mock_calls("《巴比伦塔》是特德·姜写的", &system, &["pomelo_write_work"]);
    let (r, args) = act::replacing(&calls[0].arguments);
    assert_eq!(r, Some(format!("{}-1", b1.run_id)));
    let (run, pos, tool) = act::card::find_ref(&c, &runs, b2.run_id, r.as_deref().unwrap()).unwrap();
    assert_eq!((run, pos, tool.as_str()), (b1.run_id, 0, act::WRITE_WORK));
    assert!(args.contains("特德·姜") && !args.contains("replace"));
    act::card::replace(&c, run, pos, &book("特德·姜")).unwrap();
    let card = act::card_of(&c, b1.run_id).unwrap().unwrap();
    assert_eq!((card.items.len(), card.items[0].fields[0].after.as_str()), (1, "特德·姜"));
    // another conversation's card can't be named
    let other = begin_run(&c, None, "x", "local:x", "X").unwrap();
    assert!(act::card::find_ref(&c, &earlier_runs(&c, other.run_id).unwrap(), other.run_id, &format!("{}-1", b1.run_id)).is_err());
}

#[test]
fn reasoning_alone_fails_but_a_card_can_stand_alone() {
    let c = memory_db();
    let b = begin_run(&c, None, "查一下", "local:x", "X").unwrap();
    let mut buf = Buf { content: " \n ".into(), reasoning: "想好了".into(), ..Default::default() };
    let (o, _) = buf.outcome(false, "completed", None);
    finish(&c, b.run_id, b.reply_id, &o).unwrap();
    let p = path(&c, b.session_id).unwrap();
    assert_eq!((p[1].state.as_str(), p[1].error.as_deref()), ("failed", Some("没写出回答")));
    buf.content = "心情：开心".into();
    assert_eq!(buf.outcome(true, "completed", None).0.state, "failed");
    buf.has_output = true;
    assert_eq!(buf.outcome(true, "completed", None).0.state, "completed");
    assert_eq!(buf.outcome(true, "cancelled", None).0.state, "cancelled");
}

#[test]
fn failed_or_empty_replies_stay_out_of_history_and_errors_show() {
    let c = memory_db();
    let b1 = begin_run(&c, None, "a", "local:x", "X").unwrap();
    finish(&c, b1.run_id, b1.reply_id, &Outcome { state: "failed", error: Some("连不上云端模型".into()), ..Default::default() }).unwrap();
    let p = path(&c, b1.session_id).unwrap();
    assert_eq!((p[1].state.as_str(), p[1].error.as_deref()), ("failed", Some("连不上云端模型")));
    let b2 = begin_run(&c, Some(b1.session_id), "b", "local:x", "X").unwrap();
    assert_eq!(uncached(b2.request.messages()), [Msg::new("user", "a"), Msg::new("user", "b")]);
    // a cancelled reply with text is kept as context
    finish(&c, b2.run_id, b2.reply_id, &Outcome { content: "半句".into(), state: "cancelled", ..Default::default() }).unwrap();
    let b3 = begin_run(&c, Some(b1.session_id), "c", "local:x", "X").unwrap();
    assert_eq!(b3.request.messages().iter().filter(|m| m.role == "assistant").count(), 1);
}

#[test]
fn checkpoint_only_while_streaming_and_finish_records_usage() {
    let c = memory_db();
    let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
    checkpoint(&c, b.reply_id, "部分", "想").unwrap();
    assert_eq!(path(&c, b.session_id).unwrap()[1].content, "部分");
    finish(&c, b.run_id, b.reply_id, &Outcome { content: "全部".into(), reasoning: "想好了".into(), reasoning_ms: Some(1200), state: "completed", error: None, usage: Some((10, 20)), window: Some(8192) }).unwrap();
    checkpoint(&c, b.reply_id, "迟到的", "").unwrap(); // ignored after finishing
    let m = &path(&c, b.session_id).unwrap()[1];
    assert_eq!((m.content.as_str(), m.reasoning.as_str(), m.reasoning_ms, m.state.as_str()), ("全部", "想好了", Some(1200), "complete"));
    let (state, p, k): (String, i64, i64) = c.query_row("SELECT state, prompt_tokens, completion_tokens FROM runs", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((state.as_str(), p, k), ("completed", 10, 20));
    // a run is finished once: a second finish doesn't change the run's state
    finish(&c, b.run_id, b.reply_id, &Outcome { state: "cancelled", ..Default::default() }).unwrap();
    let state: String = c.query_row("SELECT state FROM runs", [], |r| r.get(0)).unwrap();
    assert_eq!(state, "completed");
}

#[test]
fn damaged_links_fall_back_to_the_newest_child() {
    let c = memory_db();
    let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
    reply(&c, &b, "a");
    c.execute("UPDATE messages SET active_child_id = 9999 WHERE id = ?1", [b.user_id]).unwrap();
    c.execute("UPDATE sessions SET active_root_id = 8888", []).unwrap();
    let ids: Vec<i64> = path(&c, b.session_id).unwrap().iter().map(|m| m.id).collect();
    assert_eq!(ids, [b.user_id, b.reply_id]);
    // a cycle never loops
    c.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [b.user_id, b.reply_id]).unwrap();
    assert_eq!(path(&c, b.session_id).unwrap().len(), 2);
    assert!(begin_run(&c, Some(4242), "x", "local:x", "X").is_err());
    assert!(path(&c, 4242).is_err());
}

fn ids(c: &Connection, s: i64) -> Vec<i64> {
    path(c, s).unwrap().iter().map(|m| m.id).collect()
}

#[test]
fn regenerate_adds_a_sibling_reply_and_versions_keep_their_continuations() {
    let c = memory_db();
    let b1 = begin_run(&c, None, "q1", "local:a", "A").unwrap();
    reply(&c, &b1, "a1");
    let b2 = begin_run(&c, Some(b1.session_id), "q2", "local:a", "A").unwrap();
    reply(&c, &b2, "a2");

    // regenerate the first reply: only q1 goes to the model, q2/a2 stay on the old branch
    let r = begin_version(&c, b1.reply_id, None, "cloud:x", "X", &[]).unwrap();
    assert_eq!(uncached(r.request.messages()), [Msg::new("user", "q1")]);
    assert_eq!(r.user_id, b1.user_id); // the question is not duplicated
    assert_eq!(ids(&c, b1.session_id), [b1.user_id, r.reply_id]);
    let p = path(&c, b1.session_id).unwrap();
    assert_eq!((p[1].version_index, p[1].version_count, p[1].model.as_deref()), (2, 2, Some("X")));
    reply(&c, &r, "a1 again");

    // back to version 1: its continuation (q2, a2) comes back
    assert_eq!(switch_version(&c, r.reply_id, -1).unwrap(), b1.reply_id);
    assert_eq!(ids(&c, b1.session_id), [b1.user_id, b1.reply_id, b2.user_id, b2.reply_id]);
    assert_eq!(switch_version(&c, b1.reply_id, -1).unwrap(), b1.reply_id); // no wrapping
    assert_eq!(switch_version(&c, b1.reply_id, 1).unwrap(), r.reply_id);
    assert_eq!(ids(&c, b1.session_id), [b1.user_id, r.reply_id]);
}

#[test]
fn edit_adds_a_sibling_question() {
    let c = memory_db();
    let b1 = begin_run(&c, None, "第一问", "local:a", "A").unwrap();
    reply(&c, &b1, "答");
    let e = begin_version(&c, b1.user_id, Some("  改过的第一问  "), "local:a", "A", &[]).unwrap();
    assert_ne!(e.user_id, b1.user_id);
    assert_eq!(uncached(e.request.messages()), [Msg::new("user", "改过的第一问")]);
    let p = path(&c, b1.session_id).unwrap();
    assert_eq!((p[0].content.as_str(), p[0].version_index, p[0].version_count), ("改过的第一问", 2, 2));

    // editing a later question keeps the earlier turns as context
    reply(&c, &e, "新答");
    let b2 = begin_run(&c, Some(b1.session_id), "第二问", "local:a", "A").unwrap();
    reply(&c, &b2, "答二");
    let e2 = begin_version(&c, b2.user_id, Some("第二问改"), "local:a", "A", &[]).unwrap();
    assert_eq!(uncached(e2.request.messages()), [Msg::new("user", "改过的第一问"), Msg::new("assistant", "新答"), Msg::new("user", "第二问改")]);

    assert!(begin_version(&c, b2.user_id, Some("   "), "local:a", "A", &[]).is_err());
    assert!(begin_version(&c, b2.reply_id, Some("x"), "local:a", "A", &[]).is_err()); // replies aren't edited
    assert!(begin_version(&c, e2.reply_id, None, "local:a", "A", &[]).is_err()); // still streaming
    assert!(begin_version(&c, b2.user_id, None, "local:a", "A", &[]).is_err()); // questions aren't regenerated
}

#[test]
fn the_main_conversation_has_the_persona_batches_and_only_its_last_question_changes() {
    use crate::youzi::{prompts, talk};
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    let b1 = begin_run_in(&c, main, &["早".to_string()], "local:x", "X", &Extras::default()).unwrap();
    let sys = &b1.request.messages()[0].content;
    // 2.0 P5: the 记忆本's rules (the first meeting's while it's empty) and its pinned layer
    assert!(sys.starts_with(prompts::FLOOR) && sys.contains("你是柚子") && sys.contains(memory::RULES) && sys.contains(memory::FIRST_MEETING) && sys.contains(talk::MOOD_RULE), "{sys}");
    assert!(sys.ends_with("【记忆本 · 常驻】柚子记下的关于 Elen 的事，方括号里是编号，改、合并、挪、删时用\n记忆本还是空的"), "{sys}");
    reply(&c, &b1, "早呀");
    // three lines from the queue: three questions in a row, one reply that gets them together
    let lines: Vec<String> = ["一", "二", "三"].map(String::from).to_vec();
    let b2 = begin_run_in(&c, main, &lines, "local:x", "X", &Extras::default()).unwrap();
    assert_eq!(b2.request.messages().last().unwrap(), &Msg::new("user", "一\n\n二\n\n三"));
    let p = path(&c, main).unwrap();
    assert_eq!(p.iter().map(|m| (m.role.as_str(), m.content.as_str())).collect::<Vec<_>>(), [("user", "早"), ("assistant", "早呀"), ("user", "一"), ("user", "二"), ("user", "三"), ("assistant", "")]);
    reply(&c, &b2, "都收到");
    // a schedule's result joins after it
    let joined = talk::append(&c, "定时 · 早报", "今天三件事", None).unwrap();
    // an earlier reply can't be regenerated; the last one can, and the old one goes (the joined message follows)
    assert_eq!(begin_version(&c, b1.reply_id, None, "local:x", "X", &[]).unwrap_err(), "主对话里只能动最后一问");
    let r = begin_version(&c, b2.reply_id, None, "local:x", "X", &[]).unwrap();
    reply(&c, &r, "再说一遍");
    let p = path(&c, main).unwrap();
    assert_eq!(p.iter().map(|m| m.id).collect::<Vec<_>>()[5..], [r.reply_id, joined]);
    assert!(p.iter().all(|m| m.version_count == 1));
    assert!(node(&c, b2.reply_id).is_err());
    // edited and resent: the old question (and its reply) go
    let e = begin_version(&c, p[4].id, Some("三，改了"), "local:x", "X", &[]).unwrap();
    reply(&c, &e, "好");
    let p = path(&c, main).unwrap();
    assert_eq!(p.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["早", "早呀", "一", "二", "三，改了", "好", "今天三件事"]);
    assert_eq!(p[6].tag.as_deref(), Some("定时 · 早报"));
    assert!(p[6].unseen);
    talk::seen(&c).unwrap();
    assert_eq!(talk::unseen(&c), 0);
}

#[test]
fn the_main_conversation_looks_back_one_page_for_pending_cards() {
    use crate::youzi::talk;
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    let mut runs = vec![];
    for i in 0..25 {
        let b = begin_run_in(&c, main, &[format!("问{i}")], "local:x", "X", &Extras::default()).unwrap();
        reply(&c, &b, "好");
        runs.push(b.run_id);
    }
    let back = earlier_runs(&c, runs[24]).unwrap();
    assert_eq!(back.len(), talk::PAGE / 2 - 1);
    assert!(!back.contains(&runs[0]) && back.contains(&runs[23]));
}

fn reads() -> (usize, usize) {
    READS.with(|r| r.replace((0, 0)))
}

/// 2.0 review: a main conversation of thousands of messages; sending, a page, the last question read only what they use
/// (the old whole-path walk is the reference), even after a regenerated reply moved a joined one under it.
#[test]
fn the_main_conversation_reads_only_its_recent_part() {
    use crate::youzi::{store, talk};
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    let tx = Tx::begin(&c).unwrap();
    let mut parent: Option<i64> = None;
    let mut ids = vec![];
    for i in 0..3000 {
        let role = if i % 2 == 0 { "user" } else { "assistant" };
        tx.execute("INSERT INTO messages (session_id, parent_id, role, content, state) VALUES (?1, ?2, ?3, ?4, 'complete')", params![main, parent, role, format!("第 {i} 句")]).unwrap();
        let id = tx.last_insert_rowid();
        match parent {
            Some(p) => tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [id, p]),
            None => tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [id, main]),
        }
        .unwrap();
        parent = Some(id);
        ids.push(id);
    }
    tx.commit().unwrap();
    // a 定时 result joined, then the last reply regenerated: the joined one now follows a reply with a larger id
    let joined = talk::append(&c, "定时 · 早报", "今天三件事", None).unwrap();
    let r = begin_version(&c, ids[2999], None, "local:x", "X", &[]).unwrap();
    reply(&c, &r, "第 2999 句，重写的");
    let from = ids[2900];
    store::pref_set(&c, "talk.raw_from", &from).unwrap();
    let all = path(&c, main).unwrap();
    assert_eq!(all.iter().rev().take(2).map(|m| m.id).collect::<Vec<_>>(), [joined, r.reply_id]);
    assert_eq!(all.len(), 3001);

    // pages, as the whole path cuts them
    reads();
    let (p, more) = page(&c, main, None, talk::PAGE).unwrap();
    assert_eq!((p.as_slice(), more), (&all[all.len() - talk::PAGE..], true));
    let (n, filled) = reads();
    assert!(n <= talk::PAGE + 1 && filled == talk::PAGE, "{n} {filled}");
    assert_eq!(page(&c, main, Some(all[100].id), talk::PAGE).unwrap(), (all[60..100].to_vec(), true));
    assert_eq!(page(&c, main, Some(all[10].id), talk::PAGE).unwrap(), (all[..10].to_vec(), false));
    assert_eq!(page(&c, main, Some(all[0].id), talk::PAGE).unwrap(), (vec![], false));
    // the last question and the end, without walking
    assert_eq!(talk::last_question(&c, main).unwrap(), all.iter().rev().find(|m| m.role == "user").map(|m| m.id));
    assert_eq!(leaf(&c, main).unwrap(), Some(joined));

    // sending: the request is what the whole path gave, and only the recent part was read
    let recent: Vec<&Message> = all.iter().filter(|m| m.id >= from).collect();
    let turns = recent.iter().map(|m| turn_of(&c, m)).collect::<Result<Vec<_>, _>>().unwrap();
    let want = context::request_at(&c, main, &turns, "新的一句", Some(from)).unwrap();
    reads();
    let b = begin_run_in(&c, main, &["新的一句".to_string()], "local:x", "X", &Extras::default()).unwrap();
    let (n, filled) = reads();
    assert_eq!((b.request.history.clone(), b.request.main_from), (want.history, Some(from)));
    assert!(n <= recent.len() + 1 && filled == recent.len(), "read {n}, filled {filled} of {}", recent.len());
    // it went at the end (after the joined one)
    let q: Option<i64> = c.query_row("SELECT parent_id FROM messages WHERE id = ?1", [b.user_id], |x| x.get(0)).unwrap();
    assert_eq!(q, Some(joined));
    reply(&c, &b, "好");

    // regenerating it: its history is the path up to the question, from `from` on
    let all = path(&c, main).unwrap();
    let at = all.iter().position(|m| m.id == b.user_id).unwrap();
    let before: Vec<String> = all[..at].iter().filter(|m| m.id >= from && !m.content.trim().is_empty()).map(|m| m.content.clone()).collect();
    reads();
    let v = begin_version(&c, b.reply_id, None, "local:x", "X", &[]).unwrap();
    let (n, _) = reads();
    assert_eq!(v.request.history.iter().map(|m| m.content.clone()).collect::<Vec<_>>(), before);
    assert!(n < 200, "{n}");
}

/// 2.0 review: a line sent while the queue isn't empty (a restart left it) goes behind the queued ones, in one batch.
#[test]
fn a_new_line_goes_behind_the_queue() {
    use crate::youzi::talk;
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    talk::enqueue(&c, main, "一", &[]).unwrap();
    talk::enqueue(&c, main, "二", &[]).unwrap();
    let (b, files) = begin_after_queue(&c, main, "三", "local:x", "X", Extras::default()).unwrap();
    assert!(files.is_empty());
    assert_eq!(b.request.messages().last().unwrap().content, "一\n\n二\n\n三");
    assert_eq!(path(&c, main).unwrap().iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["一", "二", "三", ""]);
    assert!(talk::queue(&c, main).unwrap().is_empty());
    // nothing queued: just the line
    reply(&c, &b, "好");
    let (b, _) = begin_after_queue(&c, main, "四", "local:x", "X", Extras::default()).unwrap();
    assert_eq!(b.request.messages().last().unwrap().content, "四");
}

/// 2.0 review: a 委派's conclusion (a tagged question) isn't mine to edit, nor the last question of mine; its reply is
/// regenerated as the last one.
#[test]
fn a_conclusion_that_came_back_is_no_question_of_mine() {
    use crate::youzi::talk;
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    let q = begin_run_in(&c, main, &["查一查".to_string()], "local:x", "X", &Extras::default()).unwrap();
    reply(&c, &q, "交给 Worker 了");
    let d = begin_run_in(&c, main, &["委派的事：查一查\n\n做完了".to_string()], "local:x", "X", &Extras { tag: Some("委派 · Worker".into()), ..Default::default() }).unwrap();
    reply(&c, &d, "Worker 做完了");
    assert_eq!(talk::last_question(&c, main).unwrap(), Some(q.user_id));
    assert_eq!(talk::last_asked(&c, main).unwrap(), Some(d.user_id));
    assert_eq!(begin_version(&c, d.user_id, Some("改"), "local:x", "X", &[]).unwrap_err(), "只能修改自己的问题");
    assert_eq!(begin_version(&c, q.reply_id, None, "local:x", "X", &[]).unwrap_err(), "主对话里只能动最后一问");
    let again = begin_version(&c, d.reply_id, None, "local:x", "X", &[]).unwrap();
    reply(&c, &again, "再说一遍");
    // my own last question may still be changed and resent
    let e = begin_version(&c, q.user_id, Some("查一查，改了"), "local:x", "X", &[]).unwrap();
    assert_eq!(e.request.prompt, "查一查，改了");
}

/// 2.0 review: the 记忆本's history pointing at a reply that was regenerated (or whose question was edited) leads to
/// the new reply; the row itself stays as the undoable step wrote it.
#[test]
fn the_memo_history_follows_a_regenerated_reply() {
    use crate::youzi::{memory, talk};
    let c = memory_db();
    let main = talk::main_id(&c).unwrap();
    let b = begin_run_in(&c, main, &["记住我不吃香菜".to_string()], "local:x", "X", &Extras::default()).unwrap();
    let g = memory::groups(&c).unwrap()[0].id;
    let m = memory::add(&c, g, "不吃香菜", "pinned", memory::By::youzi(Some(b.reply_id))).unwrap();
    reply(&c, &b, "记下了");
    let r = begin_version(&c, b.reply_id, None, "local:x", "X", &[]).unwrap();
    reply(&c, &r, "记下了。");
    assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(r.reply_id));
    let r2 = begin_version(&c, r.reply_id, None, "local:x", "X", &[]).unwrap();
    reply(&c, &r2, "好");
    assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(r2.reply_id));
    let e = begin_version(&c, b.user_id, Some("记住我不吃香菜和葱"), "local:x", "X", &[]).unwrap();
    assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(e.reply_id));
    let row: Option<i64> = c.query_row("SELECT message_id FROM memo_history WHERE memo_id = ?1", [m], |x| x.get(0)).unwrap();
    assert_eq!(row, Some(b.reply_id));
}

#[test]
fn attachments_go_with_their_own_question_in_the_main_conversation() {
    use crate::youzi::files::tests::add;
    use crate::youzi::talk;
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("youzi-chat-files");
    let att = add(&c, &dir, "初稿.md", b"# Intro\nhello");
    let passage = Passage { artifact_id: 0, segment_ordinal: 0, label: "别的.md · 第 1 段".into(), content: "检索到的".into(), kb: Some(knowledge::KbRef { source: 5, path: "别的.md".into(), library: "生活".into() }) };
    let extras = Extras { attachments: vec![att], passages: vec![passage.clone()], ..Default::default() };
    let main = talk::main_id(&c).unwrap();
    let b = begin_run_in(&c, main, &["看看".to_string()], "local:x", "X", &extras).unwrap();
    assert_eq!(b.request.sources.iter().map(|s| s.kind).collect::<Vec<_>>(), [reading::Kind::Attachment, reading::Kind::Knowledge]);
    assert_eq!(reading::passages_of(&c, b.run_id).unwrap(), [passage]);
    assert_eq!(path(&c, main).unwrap()[0].files.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["初稿.md"]);
    reply(&c, &b, "好");
    // the next question goes without it in the main conversation, with it in a 子对话
    let b2 = begin_run_in(&c, main, &["继续".to_string()], "local:x", "X", &Extras::default()).unwrap();
    assert!(b2.request.sources.is_empty());
    let s = begin_run(&c, None, "看看", "local:x", "X").unwrap();
    files::attach(&c, s.user_id, &[att]).unwrap();
    reply(&c, &s, "好");
    let s2 = begin_run(&c, Some(s.session_id), "继续", "local:x", "X").unwrap();
    assert_eq!(s2.request.sources.iter().map(|s| s.kind).collect::<Vec<_>>(), [reading::Kind::Attachment]);
    // a deleted copy can't be sent
    c.execute("UPDATE artifacts SET deleted_at = 'x' WHERE id = ?1", [att]).unwrap();
    let bad = Extras { attachments: vec![att], ..Default::default() };
    assert!(begin_run_in(&c, main, &["q".to_string()], "local:x", "X", &bad).unwrap_err().contains("已删除"));
}

#[test]
fn memories_stay_with_the_run() {
    let c = memory_db();
    let side = crate::youzi::library::create(&c, "考官", "你是考官", None).unwrap();
    let used = vec![UsedMemory { memory_id: Some(1), content: "住在新加坡".into(), noted_on: "2026-10-01".into() }];
    let b = begin_run_in(&c, side, &["天气".to_string()], "local:x", "X", &Extras::default()).unwrap();
    memory::record_used(&c, b.run_id, &used).unwrap();
    // 2.0 P5: a 子对话 gets no 记忆本; memories found for a run (the archive's) stay with it
    assert_eq!(b.request.messages()[0].content, "你是考官");
    reply(&c, &b, "晴");
    assert_eq!(path(&c, side).unwrap()[1].memories, used);
}

/// The lookup loop with the mock model (or a scripted one) over an in-memory pomelo.db.
struct TestHost {
    pomelo: Connection,
    access: data::Access,
    /// Every request: its messages and options.
    requests: Vec<(Vec<Msg>, Options)>,
    recorded: std::cell::RefCell<Vec<(usize, usize, ToolCall, Query)>>,
    content: String,
    /// Always ask for one more lookup.
    greedy: bool,
    /// The first round asks for these.
    script: Vec<ToolCall>,
    /// 查知识库's look: images waiting for the next request; a real image to look at (else a stand-in).
    images: Vec<Image>,
    kb_image: Option<std::path::PathBuf>,
    /// Offer ASK too (a cloud model's).
    with_ask: bool,
    /// What each coming round calls.
    rounds: std::collections::VecDeque<ToolCall>,
    /// Refuse requests with tools (like a model without tool support).
    reject_tools: bool,
    /// Mock by default; the real-model harness points it at a cloud model.
    target: Target,
    reasoning: String,
    /// The reply's numbered sources (pomelo_search here finds by words in a search.db made from `pomelo`).
    sources: Sources,
    /// What the write tools proposed (the card), and the question they read dates from.
    proposals: Vec<act::Proposal>,
    question: String,
    /// Skills the question asks for (keys).
    /// 读文件: youzi.db with the question's files.
    youzi: Option<Connection>,
    materials: Vec<skills::files::Material>,
    /// The toolboxes: what they may change, the reply whose card they fill (in `youzi`).
    editable: Vec<skills::toolbox::Editable>,
    run_id: i64,
    /// Excel 工具箱's changes in this reply (drafts.rs).
    draft: Option<crate::youzi::drafts::Draft>,
    /// Where files are written without a click (fileundo.rs): a pretend Desktop and Trash in the temporary folder.
    place: crate::youzi::fileundo::Place,
    /// 读文件's images / look: where `youzi`'s stored copies are, and how many this reply looked at.
    files_dir: Option<std::path::PathBuf>,
    looked: usize,
    /// 记忆本 and 定时任务 (youzi.db through AppState, as AppHost runs them: memory::apply, own::run_schedule).
    state: Option<crate::AppState>,
}

impl TestHost {
    /// 引擎工具 as AppHost runs them, through the installed `engine` (on the question's stored files; no ledger in
    /// mock mode, nothing paid). POMELO_MATHPIX_KEY_FILE (real_pdf_toolkit): the real Mathpix, into the shared
    /// ledger, and a quote the spend rule asks about is answered no.
    fn engine(&mut self, name: &str, arguments: &str, budget: i64) -> data::Answer {
        use skills::enginekit;
        let failed = |text: String| data::Answer { module: None, label: format!("引擎 · {name} · 没成"), state: "failed", text, records: vec![] };
        // 联网搜索: made up as AppHost does in mock mode
        if name == skills::web::TOOL {
            return skills::mock_web(&serde_json::from_str(arguments).unwrap_or_default(), &mut self.sources, budget);
        }
        let (Some(youzi), Some(dir)) = (&self.youzi, &self.files_dir) else { return failed("没有文件".into()) };
        let Some(cat) = enginekit::installed_for_tests() else { return failed("没装 engine".into()) };
        let mut allowed: Vec<enginekit::Allowed> = self.materials.iter().filter_map(|m| files::path_of(youzi, dir, m.artifact).ok().map(|path| enginekit::Allowed { id: m.name.clone(), path, artifact: Some(m.artifact), kb: None })).collect();
        // the question's files a toolbox may change: their originals; this reply's draft over them
        let editable = self.editable.clone();
        for a in &mut allowed {
            if let Some(f) = editable.iter().find(|f| f.name == a.id) {
                a.path = std::path::PathBuf::from(&f.path);
            }
        }
        if self.draft.as_ref().is_none_or(|d| d.staged.is_none()) {
            allowed.extend(editable.iter().filter(|f| !allowed.iter().any(|a| a.id == f.name)).map(|f| enginekit::Allowed { id: f.name.clone(), path: std::path::PathBuf::from(&f.path), artifact: None, kb: None }).collect::<Vec<_>>());
        }
        if let Some(d) = &self.draft {
            d.over(&mut allowed);
        }
        let cloud = matches!(self.target, Target::Cloud { .. });
        let room = MAX_IMAGES.saturating_sub(self.looked);
        let args = match enginekit::adjust(name, serde_json::from_str(arguments).unwrap_or_default(), cloud, room, false) {
            Ok(a) => a,
            Err(e) => return failed(e),
        };
        // the write tools: into the card as AppHost does (drafts.rs)
        if cat.get(name).is_some_and(|(_, s)| s.effects.writes != engine_core::tool::Writes::None) && !cat.continues(name, &args) {
            let (what, files) = (format!("{} 工具箱", cat.engine_of(name).unwrap_or("")), &self.editable);
            let draft = self.draft.get_or_insert_with(|| crate::youzi::drafts::Draft::new(self.run_id));
            let plan = match crate::youzi::drafts::plan(youzi, draft, files, name, &args, &self.place, &cat) {
                Ok(p) => p,
                Err(e) => return failed(e),
            };
            return match crate::youzi::drafts::call(&cat, &plan, &allowed, enginekit::app_and_ledger(crate::youzi::Mode::Mock), &|| false) {
                Ok(engine_core::runtime::Called::Done(out)) => match crate::youzi::drafts::settle(youzi, draft, &plan, &allowed, &out, &cat) {
                    Ok((text, carded)) => data::Answer { module: None, label: format!("{what} · {name}{}", if carded { " · 放进卡片" } else { "" }), state: "ok", text, records: vec![] },
                    Err(e) => failed(e),
                },
                Ok(engine_core::runtime::Called::Failed(e)) => enginekit::failed(name, &e),
                Ok(_) => failed("要先问".into()),
                Err(e) => failed(e),
            };
        }
        let file = args["file"].as_str().and_then(|f| enginekit::resolve(&allowed, f).ok()).cloned();
        let mathpix = std::env::var("POMELO_MATHPIX_KEY_FILE").ok().map(|f| {
            let lines: Vec<String> = std::fs::read_to_string(f).expect("the Mathpix key file").lines().map(|l| l.trim().rsplit('=').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).collect();
            (zeroize::Zeroizing::new(lines[0].clone()), zeroize::Zeroizing::new(lines[1].clone()))
        });
        let who = if mathpix.is_some() { (enginekit::TEST_APP.to_string(), None) } else { enginekit::app_and_ledger(crate::youzi::Mode::Mock) };
        match enginekit::call_with(&cat, name, &args, &allowed, &enginekit::Keys { mathpix, ..Default::default() }, who, false, &|| false) {
            Ok(engine_core::runtime::Called::Done(out)) => {
                let (a, images) = enginekit::answer(name, file.as_ref(), &allowed, &out, &mut self.sources, cloud, room, self.images.len(), budget);
                self.looked += images.len();
                self.images.extend(images);
                a
            }
            Ok(engine_core::runtime::Called::Quote { why, .. }) => failed(format!("要先问用户（{}），测试里答否，没发请求。", why.unwrap_or_default())),
            Ok(engine_core::runtime::Called::Failed(e)) => enginekit::failed(name, &e),
            Err(e) => failed(e),
        }
    }

    /// 读文件's images / look as AppHost does them, on the stored copy.
    fn file_images(&mut self, arguments: &str) -> data::Answer {
        let failed = |label: String, why: String| data::Answer { module: None, label: format!("读文件 · {label}"), state: "failed", text: format!("没成：{why}"), records: vec![] };
        let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
        let look = args["view"] == "look";
        if look && !matches!(self.target, Target::Cloud { .. }) {
            return failed("看图".into(), "只有云端模型能看图片".into());
        }
        if look && self.looked >= MAX_IMAGES {
            return failed("看图 · 太多了".into(), format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"));
        }
        let m = match skills::files::pick_one(&self.materials, &args) {
            Ok(m) => m.clone(),
            Err(e) => return failed("没有这个文件".into(), e),
        };
        let (Some(p), Some(dir)) = (&self.youzi, &self.files_dir) else { return failed("没有文件".into(), "没有文件".into()) };
        let data = std::fs::read(files::path_of(p, dir, m.artifact).unwrap()).unwrap();
        let ext = skills::files::ext_of(&m.name);
        if !look {
            return match crate::youzi::office::images_text(&m.name, &data, &ext) {
                Ok(text) => data::Answer { module: None, label: format!("读文件 · 《{}》里的图片", m.name), state: "ok", text, records: vec![] },
                Err(e) => failed(format!("《{}》", m.name), e),
            };
        }
        match crate::youzi::office::look_at(&data, &ext, &args, &std::env::temp_dir().join("pomelo-test-images")) {
            Ok((place, media_type, b64)) => {
                let number = args["image"].as_i64().or_else(|| args["page"].as_i64()).unwrap_or(0);
                let n = self.sources.passage(m.artifact, skills::files::IMAGE_SEGMENT + number, &format!("{} · {place}", m.name), "附件和资料", &format!("（看的是图片：{place}）"));
                self.looked += 1;
                self.images.push(Image { media_type, data: b64 });
                data::Answer { module: None, label: format!("读文件 · 看《{}》{place}", m.name), state: "ok", text: format!("[{n}] 《{}》{place} 附在下面那条消息里：看了再回答，用到时标 [{n}]。", m.name), records: vec![] }
            }
            Err(e) => failed(format!("《{}》", m.name), e),
        }
    }
    fn new(pomelo: Connection, access: data::Access) -> Self {
        TestHost { pomelo, access, requests: vec![], recorded: Default::default(), content: String::new(), greedy: false, with_ask: false, rounds: Default::default(), script: vec![], images: vec![], kb_image: None, reject_tools: false, target: Target::Mock { thinking: false, bill: None }, reasoning: String::new(), sources: Sources::default(), proposals: vec![], question: String::new(), youzi: None, materials: vec![], editable: vec![], run_id: 0, draft: None, place: crate::youzi::fileundo::Place::test(&std::env::temp_dir().join(format!("pomelo-test-{}-place", std::process::id()))), files_dir: None, looked: 0, state: None }
    }
}

impl Host for TestHost {
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
        self.requests.push((messages.clone(), opts.clone()));
        let mut r = Round::default();
        if self.reject_tools && !opts.tools.is_empty() {
            return (Err(provider::failure::REQUEST.into()), r);
        }
        if !opts.no_calls {
            if let Some(call) = self.rounds.pop_front() {
                r.calls = vec![call];
                return (Ok(()), r);
            }
        }
        if !self.script.is_empty() && !opts.no_calls {
            r.calls = std::mem::take(&mut self.script);
            return (Ok(()), r);
        }
        if self.greedy && !opts.no_calls {
            r.calls = vec![ToolCall { id: String::new(), name: "pomelo_jobs".into(), arguments: r#"{"view":"stats"}"#.into() }];
            r.details = vec![serde_json::json!({ "type": "reasoning.encrypted", "data": format!("sig{}", self.requests.len()) })];
            return (Ok(()), r);
        }
        let res = provider::stream(self.target.clone(), messages, opts, |e| match e {
            Event::Content(t) => r.content.push_str(&t),
            Event::Reasoning(t) => r.reasoning.push_str(&t),
            Event::ToolCalls(c) => r.calls = c,
            // (Gemini refuses the next request without its calls' signatures)
            Event::ReasoningDetails(d) => r.details = d,
            _ => {}
        })
        .await;
        self.content.push_str(&r.content);
        self.reasoning.push_str(&r.reasoning);
        (res, r)
    }
    async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        match call.name.as_str() {
            // ASK: answered at once here (the Gate has its own test)
            ask::TOOL => match ask::parse(&call.arguments) {
                Ok(q) => data::Answer { module: None, label: "问了你".into(), state: "ok", text: ask::answer_text(&q, &q.iter().map(|x| ask::Answer { picked: x.options.first().cloned().into_iter().collect(), other: if x.options.is_empty() { "你定".into() } else { String::new() } }).collect::<Vec<_>>()).unwrap(), records: vec![] },
                Err(e) => data::Answer { module: None, label: "没问成".into(), state: "failed", text: e, records: vec![] },
            },
            cite::SEARCH => {
                let req = match cite::request(&self.access, &call.arguments) {
                    Ok(r) => r,
                    Err(a) => return a,
                };
                let s = crate::search::store::tests::memory_db();
                for (i, src) in crate::search::sources::SOURCES.iter().enumerate().filter(|(_, x)| x.db == crate::search::sources::Db::Pomelo) {
                    crate::search::indexer::apply(&s, i, crate::search::sources::read(&self.pomelo, src).unwrap()).unwrap();
                }
                let mask = crate::search::query::allowed(&req.modules, &[], &self.access.hidden, self.access.cloud.then_some(&self.access.cloud_allowed[..]));
                let exclude = crate::search::query::excluded(&data::custom_keys(&self.pomelo), &req.modules, &self.access.hidden, self.access.cloud.then_some(&self.access.cloud_allowed[..]));
                let found = crate::search::query::found_by_words(&s, &req.text, mask, &exclude, 12).unwrap();
                cite::results(&req.text, &crate::search::query::Answer { found, note: None }, &mut self.sources, budget)
            }
            name if skills::enginekit::is_tool(name) => self.engine(name, &call.arguments, budget),
            skills::files::TOOL if matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("images" | "look")) => self.file_images(&call.arguments),
            skills::files::TOOL => match &self.youzi {
                Some(p) => skills::files::run(p, &self.materials, &mut self.sources, &call.arguments, budget, true),
                None => data::Answer { module: None, label: "读文件 · 没有文件".into(), state: "failed", text: "没有文件".into(), records: vec![] },
            },
            skills::KB_TOOL if call.arguments.contains("files") && self.kb_image.is_some() => {
                data::Answer { module: None, label: "知识库 · 文件（1 个）".into(), state: "ok", text: "知识库（资料）里一共 1 个文件：\n- 资料/The World This Week.png（图片，用 look 看 · 80 KB · 2026-10-18）".into(), records: vec![] }
            }
            skills::KB_TOOL if call.arguments.contains("look") => {
                let image = match &self.kb_image {
                    Some(p) => {
                        let (media_type, data) = crate::youzi::office::image_for_model(p, "image/png", &std::env::temp_dir().join("pomelo-test-images")).unwrap();
                        Image { media_type, data }
                    }
                    None => Image { media_type: "image/png".into(), data: "iVBOR".into() },
                };
                self.images.push(image);
                data::Answer { module: None, label: "知识库 · 看图《白板.png》".into(), state: "ok", text: "[1] 图片《白板.png》附在下面那条消息里".into(), records: vec![] }
            }
            cite::READ => cite::read_with(&self.access, &self.sources, &call.arguments, budget, |_, kind, id| {
                data::record_text(&self.pomelo, data::tests::TODAY, &data::PageRef { kind: kind.into(), id }).map(|(_, t, _)| t)
            }),
            // 记忆本 as AppHost runs it (memory::run_tool: add's likeness check needs the vector service, off in tests)
            name if name == crate::youzi::memory::TOOL => {
                use crate::youzi::memory;
                let Some(st) = &self.state else { return data::Answer::failed("记忆 · 没有", "没有记忆本") };
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
                match args["action"].as_str() {
                    Some(memory::FIND) => memory::found_answer(&memory::by_words(st, args["query"].as_str().unwrap_or(""))),
                    Some(memory::TIDY) => memory::tidy_asked(st),
                    _ => memory::apply(st, &args, self.run_id),
                }
            }
            name if name == crate::youzi::own::SCHEDULE => match &self.state {
                Some(st) => crate::youzi::own::run_schedule(st, &call.arguments),
                None => data::Answer::failed("定时任务 · 没有", "没有"),
            },
            // the SKILL itself is tested in rater/qbank.rs: here what the conversation asked for, as if carded
            skills::qbank::TOOL => data::Answer { module: Some(data::RATER.into()), label: format!("题库 · {}（测试）", skills::qbank::category(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["category"].as_str().unwrap_or("")).unwrap_or_default()), state: "ok", text: format!("已放进确认卡片（测试，没真的出题）：{}。回答里简单说出了哪些、请用户在卡片里确认。", call.arguments), records: vec![] },
            skills::SEEKER_TOOL => match &self.youzi {
                Some(p) => skills::seeker::run(p, crate::youzi::Mode::Mock, &self.access, &call.arguments, budget),
                None => data::Answer { module: None, label: "Seeker 资料 · 没有".into(), state: "failed", text: "没有资料".into(), records: vec![] },
            },
            // POMELO_REAL_WEB=1: real book / film lookups (web search stays mocked)
            name if skills::is_tool(name) => {
                let reach = skills::works::Reach { tmdb: std::env::var("POMELO_TMDB_TOKEN").ok(), contact: std::env::var("POMELO_CONTACT").ok() };
                skills::run_with(!real_web(), reach, &mut self.sources, name, &call.arguments, budget).await
            }
            name if tools::handler(name) == Some(tools::Handler::Act) => {
                let Some(name) = tools::write_operation(name, &call.arguments) else { return data::Answer::failed("没提议成", "action 只能是 add / edit") };
                if let Some(r) = act::refused(&self.access, name, &call.arguments) {
                    return r;
                }
                // `replace`: an item of this reply's card (the test's card is `proposals`)
                let (replace, arguments) = act::replacing(&call.arguments);
                let arguments = match act::work_to_look_up(name, &arguments) {
                    Some((module, title, hint)) => {
                        let which = if module == "books" { skills::works::Which::Books } else { skills::works::Which::Films };
                        act::with_work(&arguments, skills::works::find(which, &title, hint.as_deref(), skills::works::Reach::default(), !real_web()).await.ok().flatten().as_ref())
                    }
                    None => arguments,
                };
                let at = replace.as_deref().and_then(|r| r.rsplit('-').next()?.trim().parse::<usize>().ok()).filter(|n| *n >= 1 && *n <= self.proposals.len());
                if replace.is_some() && at.is_none() {
                    return act::answer(name, Err("卡片里没有这一条".into()), false);
                }
                match act::propose(&self.pomelo, name, &arguments, &self.question, data::tests::TODAY) {
                    Ok(p) => {
                        let n = match at {
                            Some(n) => {
                                self.proposals[n - 1] = p;
                                n
                            }
                            None => {
                                self.proposals.push(p);
                                self.proposals.len()
                            }
                        };
                        act::answer(name, Ok((&act::card::reference(self.run_id, n as i64 - 1), n, &self.proposals[n - 1])), at.is_some())
                    }
                    Err(e) => act::answer(name, Err(e), false),
                }
            }
            _ => data::run(&self.pomelo, &self.access, &call.name, &call.arguments, data::tests::TODAY, budget),
        }
    }
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
        self.recorded.borrow_mut().push((position, round, call.clone(), q));
    }
    fn fold_usage(&self) {}
    fn take_images(&mut self) -> Vec<Image> {
        std::mem::take(&mut self.images)
    }
}

fn real_web() -> bool {
    std::env::var("POMELO_REAL_WEB").as_deref() == Ok("1")
}

/// A window like a cloud model's (the tool definitions alone take most of a small one).
fn ask(host: &mut TestHost, question: &str) -> Result<(), String> {
    ask_in(host, question, 131_072)
}

fn ask_in(host: &mut TestHost, question: &str, window: i64) -> Result<(), String> {
    ask_after(host, Request::default(), question, window)
}

/// `before`: earlier turns (history + what they looked up), as chat.rs builds them.
fn ask_after(host: &mut TestHost, before: Request, question: &str, window: i64) -> Result<(), String> {
    let all: Vec<&skills::Skill> = skills::SKILLS.iter().collect();
    // POMELO_SCHEDULED=1: asked as a 定时任务 (read-only, its note in the system message)
    let scheduled = std::env::var("POMELO_SCHEDULED").as_deref() == Ok("1");
    let mut tools = data::tools(&host.access);
    if scheduled {
        tools.retain(|t| !t["function"]["name"].as_str().is_some_and(|n| tools::handler(n) == Some(tools::Handler::Act)));
    }
    tools.extend(skills::tools(&all));
    let writing = if scheduled { String::new() } else { act::instructions(&host.pomelo, &host.access, data::tests::TODAY).unwrap() };
    let data_text = [data::instructions(data::tests::TODAY, &host.access, &tools.iter().map(tools::load::name).collect::<Vec<_>>()), writing, skills::instructions(&all)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    let mut request = Request { data: data_text, prompt: question.into(), ..before };
    if scheduled {
        let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
        request.system = crate::youzi::schedule::note("每周回顾", &rule, &format!("{} 09:00", data::tests::TODAY));
    }
    host.question = question.into();
    let access = host.access.clone();
    request.with_lookups(|q| access.may_send(q));
    // POMELO_PAGE='jobs:job:甲公司' (module:kind:title words): asked in the 小窗 on that record
    if let Some(spec) = std::env::var("POMELO_PAGE").ok().filter(|_| request.history.is_empty()) {
        let parts: Vec<&str> = spec.splitn(3, ':').collect();
        let id: i64 = host.pomelo.query_row("SELECT id FROM jobs WHERE company LIKE '%' || ?1 || '%' LIMIT 1", [parts.get(2).copied().unwrap_or("")], |r| r.get(0)).unwrap_or(0);
        let ctx = data::PageContext { module: parts[0].into(), page: Some("投递".into()), record: Some(data::PageRef { kind: parts.get(1).copied().unwrap_or("job").into(), id }), ..Default::default() };
        request.page = data::page_query(&host.pomelo, &host.access, data::tests::TODAY, &ctx);
        request.with_page(|q| access.may_send(q));
    }
    let mut tools = tools;
    if host.with_ask {
        tools.push(ask::tool());
    }
    let messages = request.messages_with(0, question);
    let est = |s: &str| context::estimate(s);
    let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| est(&m.content) + context::PER_MESSAGE).sum::<i64>();
    tauri::async_runtime::block_on(answer_with_lookups(host, &tools, &[], &Default::default(), &Counter::for_target(&host.target), &request, messages, window, used))
}

/// Made-up data only (what a cloud model may be sent in a test).
pub(crate) fn made_up_db() -> Connection {
    let c = crate::db::tests::memory_db();
    data::tests::seed_jobs(&c);
    data::tests::seed_finance(&c);
    seed_more(&c);
    c
}

/// What the import files lack for the seven questions: holdings, recent task activity, a trip.
fn seed_more(c: &Connection) {
    use crate::modules::{finance, packing, todo};
    let v = |j: serde_json::Value| j;
    let ib = finance::create_account(c, serde_json::from_value(v(serde_json::json!({ "name": "盈透", "kind": "broker", "currency": "USD" }))).unwrap()).unwrap().id;
    let h = |n: &str, q: f64, p: f64| -> finance::HoldingInput { serde_json::from_value(serde_json::json!({ "name": n, "quantity": q, "price": p })).unwrap() };
    finance::save_holdings(c, ib, "2026-05-01", &[h("VOO", 10.0, 480.0), h("AAPL", 20.0, 190.0)]).unwrap();
    finance::save_holdings(c, ib, "2026-10-01", &[h("VOO", 12.0, 530.0), h("AAPL", 20.0, 170.0), h("NVDA", 5.0, 150.0)]).unwrap();
    let bal = |id: i64, amount: i64| -> finance::BalanceInput { serde_json::from_value(serde_json::json!({ "accountId": id, "amount": amount })).unwrap() };
    let usd = |r: f64| -> finance::RateInput { serde_json::from_value(serde_json::json!({ "currency": "USD", "rate": r })).unwrap() };
    finance::save_balances(c, "2026-05-01", &[bal(ib, 860_000)], &[usd(7.2)]).unwrap();
    finance::save_balances(c, "2026-10-01", &[bal(ib, 1_051_000)], &[usd(7.1)]).unwrap();

    let g = todo::create_group(c, "毕业").unwrap().id;
    let goal = |name: &str| todo::create_goal(c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": name, "endDate": "2026-12-31" })).unwrap()).unwrap().id;
    let (thesis, gym) = (goal("论文初稿"), goal("考雅思"));
    let task = |title: &str, goal: Option<i64>, due: Option<&str>| todo::create_task_on(c, serde_json::from_value(serde_json::json!({ "groupId": g, "goalId": goal, "title": title, "dueDate": due })).unwrap(), "2026-09-01").unwrap().id;
    for (t, day) in [("读完三篇相关文献", "2026-10-06"), ("整理实验数据", "2026-10-08"), ("和导师开会", "2026-10-09")] {
        let id = task(t, Some(thesis), None);
        todo::set_done_on(c, id, true, day).unwrap();
        c.execute("UPDATE todo_tasks SET done_at = ?1 WHERE id = ?2", (format!("{day}T06:00:00Z"), id)).unwrap();
    }
    task("交开题报告", Some(thesis), Some("2026-10-01"));
    task("背单词 List 5", Some(gym), Some("2026-09-20"));
    let old = task("整理书架", None, None);
    c.execute("UPDATE todo_tasks SET created_at = '2026-08-20T04:00:00Z' WHERE id = ?1", [old]).unwrap();

    if let Some(tp) = packing::templates(c).unwrap().first() {
        let trip = packing::create_trip(c, serde_json::from_value(serde_json::json!({ "name": "东京五天", "departOn": "2026-10-24" })).unwrap(), Some(tp.id)).unwrap().id;
        for it in packing::items(c, packing::List::Trip, trip).unwrap().into_iter().take(3) {
            packing::delete_item(c, packing::List::Trip, it.id).unwrap();
        }
    }
}

/// A real cloud model through the lookup loop (made-up data): what it looked up and what it said.
/// Opt-in: POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_MODEL=…] [POMELO_AS_CLOUD=1] [POMELO_ASK='问题1|问题2']
///   cargo test real_lookups -- --ignored --nocapture
#[test]
#[ignore]
fn real_lookups() {
    let Some((target, window)) = cloud_target() else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    // '|' separates conversations, '>>' follow-ups in one conversation
    let asks = std::env::var("POMELO_ASK").unwrap_or_else(|_| "这周该跟进哪些投递|总资产这半年怎么变的".into());
    for conversation in asks.split('|') {
        let mut access = data::Access::default();
        if std::env::var("POMELO_AS_CLOUD").as_deref() == Ok("1") {
            access = data::Access { cloud: true, cloud_allowed: data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect(), ..access };
        }
        // a cloud model gets made-up data only (the import files are real)
        let mut h = TestHost::new(made_up_db(), access);
        // a made-up note to change (the real ones aren't read here)
        h.pomelo.execute("INSERT INTO notes (content, created_at) VALUES ('周末去看了两套房，押一付三，月租 4500。#租房', '2026-10-11T03:00:00.000Z')", []).unwrap();
        h.target = target.clone();
        let mut before = Request::default();
        for q in conversation.split(">>") {
            (h.requests, h.content, h.reasoning) = (vec![], String::new(), String::new());
            h.recorded.borrow_mut().clear();
            let t = std::time::Instant::now();
            let proposed = h.proposals.len();
            let r = ask_after(&mut h, before.clone(), q, window);
            println!("\n==================== {q}  ({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
            for (_, round, call, q) in h.recorded.borrow().iter() {
                println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, q.label, q.state);
                if std::env::var("POMELO_SHOW").as_deref() == Ok("1") {
                    println!("{}", q.result);
                }
            }
            for p in &h.proposals[proposed..] {
                for c in &p.choices {
                    let fields: Vec<String> = c.fields.iter().map(|f| match &f.before { Some(b) => format!("{} {b} → {}", f.label, f.after), None => format!("{} {}", f.label, f.after) }).collect();
                    println!("  ▸ 卡片 {}：{}  [{}]", p.label, c.title, fields.join("；"));
                }
            }
            println!("--- reasoning: {} chars\n{}", h.reasoning.chars().count(), h.content);
            // this turn joins the history with what it looked up
            let queries: Vec<data::Past> = h.recorded.borrow().iter().map(|r| data::Past { round: r.1 as i64, call: r.2.clone(), q: r.3.clone(), later: vec![] }).collect();
            before.history.push(Msg::new("user", q));
            if !queries.is_empty() {
                before.looked.push((before.history.len() - 1, queries));
            }
            before.history.push(Msg::new("assistant", &h.content));
        }
    }
}

/// A real cloud model with the main conversation's own tool list (`tools::offer`, made-up data):
/// what it loads from the `pomelo_tools` directory before calling.
///   POMELO_CLOUD_KEY_FILE=… [POMELO_ASK='问题1|问题2'] cargo test real_loading -- --ignored --nocapture
#[test]
#[ignore]
fn real_loading() {
    let Some((target, window)) = cloud_target() else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    let asks = std::env::var("POMELO_ASK").unwrap_or_else(|_| "每周一早上九点提醒我看一下投递进展，帮我建成定时任务|午饭 35".into());
    let plan = sample_plan(tools::Scene::Chat, &tools::Situation::default(), &[]);
    let allowed: Vec<String> = data::MODULES.iter().map(|m| m.key.to_string()).chain([data::FIN_FLOW.to_string(), data::SEEKER.to_string()]).collect();
    for q in asks.split('|') {
        let mut h = TestHost::new(made_up_db(), data::Access { cloud: true, cloud_allowed: allowed.clone(), ..Default::default() });
        h.target = target.clone();
        h.question = q.into();
        let data_text = [data::instructions(data::tests::TODAY, &h.access, &plan.tools.iter().chain(&plan.deferred).map(tools::load::name).collect::<Vec<_>>()), act::instructions(&h.pomelo, &h.access, data::tests::TODAY).unwrap()].join("\n\n");
        let request = Request { system: crate::youzi::prompts::FLOOR.into(), data: data_text, prompt: q.into(), ..Default::default() };
        let messages = request.messages_with(0, q);
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        let t = std::time::Instant::now();
        let counter = Counter::for_target(&h.target);
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &request, messages, window, used));
        println!("\n==================== {q}  ({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
        for (_, round, call, q) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, q.label, q.state);
        }
        println!("{}", h.content);
    }
}

/// 读文件 with a real cloud model: a long made-up manual goes as its outline and the passages that
/// share words with the question; the answer is in a chapter only the outline points to.
///   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_WINDOW=16384] [POMELO_THINK=1] [POMELO_ASK='问题1|问题2'] cargo test real_read_file -- --ignored --nocapture
#[test]
#[ignore]
fn real_read_file() {
    let Some((target, window)) = cloud_target() else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    let topics = ["垃圾分类", "快递代收", "停车位", "电梯维保", "水电缴费", "宠物管理", "装修报备", "访客登记", "消防通道", "绿化养护", "噪音投诉", "公共维修"];
    let mut manual = String::from("# 物业手册\n\n这是小区物业整理的住户手册，按章节列出常见事项。\n\n");
    for i in 1..=60 {
        let (title, body) = match i {
            47 => ("进不了门怎么办".to_string(), "如果把自己关在门外，先别着急：工作日 8 点到 20 点可以到物业前台借备用门卡；夜里打值班的王师傅电话 138-0000-4827，他十五分钟内会到。换锁需要带身份证到前台登记。".to_string()),
            52 => ("年底大扫除".to_string(), "每年 12 月 20 日前后，物业会安排外墙清洗和楼道消毒，届时请关好窗户，阳台上不要晾衣服。".to_string()),
            _ => (format!("{}（{}）", topics[i % topics.len()], i), format!("关于{}的规定：请住户按照物业公告执行，有疑问可在工作时间咨询前台。", topics[i % topics.len()]).repeat(6)),
        };
        manual.push_str(&format!("## 第 {i} 章 · {title}\n\n{body}\n\n"));
    }
    let asks = std::env::var("POMELO_ASK").unwrap_or_else(|_| "我把自己锁在外面了，大半夜该找谁？|年底物业会做什么，我要注意什么？".into());
    for q in asks.split('|') {
        let youzi = crate::youzi::store::tests::memory_db();
        let dir = crate::db::tests::temp_dir("real-read-file");
        let a = files::tests::add(&youzi, &dir, "物业手册.md", manual.as_bytes());
        let sources = reading::sources(&youzi, &[], &[a], &[]).unwrap();
        let total: i64 = sources.iter().map(|s| context::estimate(&s.content)).sum();
        let (directory, picked) = skills::files::excerpts(&youzi, q, &sources, window / 3).unwrap();
        println!("\n==================== {q}\nmanual ≈ {total} tokens, window {window}; picked: {:?}", picked.iter().map(|p| p.label.clone()).collect::<Vec<_>>());
        let prompt = reading::prompt(&skills::files::long_prompt(q, &directory), &picked);
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.target = target.clone();
        h.materials = skills::files::materials(&sources);
        h.youzi = Some(youzi);
        h.sources = Sources::of_material(&picked);
        let tools = vec![skills::files::tool()];
        let think = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        let request = Request { data: skills::instructions(&[skills::skill(skills::FILES).unwrap()]), prompt: prompt.clone(), thinking: think, ..Request::default() };
        let messages = request.messages_with(0, &prompt);
        let used: i64 = messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum();
        let counter = Counter::for_target(&h.target);
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
        println!("({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
        }
        println!("--- answer (cites {:?})\n{}", cite::cited(&h.content, &h.sources.0), h.content);
    }
}

/// A case of real_toolbox: files (name, bytes, in the 知识库 rather than attached) and the
/// questions of one conversation ('>>' between them).
struct TbCase {
    name: &'static str,
    files: Vec<(String, Vec<u8>, bool)>,
    ask: String,
}

/// A .docx made by macOS (TextEdit's writer) from HTML: another program's XML than ours.
fn cocoa_docx(dir: &std::path::Path, name: &str, html: &str) -> Vec<u8> {
    let src = dir.join(format!("{name}.html"));
    let out = dir.join(format!("{name}.docx"));
    std::fs::write(&src, html).unwrap();
    let ok = std::process::Command::new("textutil").args(["-convert", "docx", "-output"]).arg(&out).arg(&src).status().unwrap();
    assert!(ok.success());
    std::fs::read(&out).unwrap()
}

fn toolbox_cases(dir: &std::path::Path) -> Vec<TbCase> {
    let make = dir.join("made");
    std::fs::create_dir_all(&make).unwrap();
    let report = cocoa_docx(&make, "report", r#"<html><body>
<h1>SA62 Week 4 Report</h1>
<p><b>Name:</b> Alex Chen&nbsp;&nbsp;<b>Mentor:</b> Dr. Wang</p>
<p><b>1. Work Completed</b></p>
<ul><li>Finished the data-cleaning scripts for the FX-trading RPA project.</li><li>Joined three requirement meetings with the business users and wrote the minutes.</li><li>Fixed two bugs in the reconciliation bot reported by the operations team.</li></ul>
<p><b>2. Milestones to Be Met</b></p>
<ul><li>Complete the private-banking FX-trading RPA project and confirm completion with the mentor and business users.</li><li>Complete the carried-over AI-training deck support and the AI-platform usage data analysis.</li><li>Confirm next-stage RPA tasks and priorities with the mentor.</li></ul>
<p><b>3. Problems and Support Needed</b></p>
<p>The test environment was down for two days, which delayed <i>user acceptance testing</i>. I need access to the new <u>staging server</u> before Friday.</p>
<table border="1"><tr><td>Task</td><td>Status</td></tr><tr><td>Data cleaning</td><td>Done</td></tr><tr><td>UAT</td><td>Delayed</td></tr></table>
<p>Thanks for your support this week.</p>
</body></html>"#);
    let resume = crate::youzi::word::markdown_to_docx("# 张小柚\n\n三年产品经验，负责过两个 App 从零到上线。我擅长和工程师一起把模糊的需求拆成能做的小步。\n\n## 工作经历\n\n**柚子科技** · 产品经理 · 2023–2026\n\n- 负责记账 App 的会员体系，付费转化提升 30%。\n- 带三个人的小组做用户访谈。\n\n## 技能\n\n熟悉数据分析，会用一点 SQL。\n\n| 技能 | 程度 |\n|---|---|\n| SQL | 熟练 |\n| Figma | 一般 |\n\n## 其他\n\n爱好：跑步、做饭。\n\n以上信息真实有效。", &[]).unwrap();
    let letter = crate::youzi::word::markdown_to_docx("# 求职信\n\n您好：\n\n我在招聘网站上看到贵公司招聘产品经理，很感兴趣。我有三年产品经验，做过记账和健身两个 App。\n\n我希望能加入贵公司，和团队一起把产品做好。期待您的回复。\n\n张小柚\n\n2026 年 10 月 19 日", &[]).unwrap();
    let mut long = String::from("# 客户服务手册\n\n");
    for i in 1..=90 {
        long.push_str(&format!("第 {i} 条：客户来电时，先确认客户的姓名和订单号；{}。\n\n", ["客户情绪激动时先道歉", "客户要求退款时按流程登记", "客户投诉物流时联系仓库", "客户询问发票时转财务"][i % 4]));
    }
    let manual = crate::youzi::word::markdown_to_docx(&long, &[]).unwrap();
    let plan = crate::youzi::word::markdown_to_docx("# 十月计划\n\n| 项目 | 负责人 | 截止 |\n|---|---|---|\n| 官网改版 |  |  |\n| 年度总结 | 小王 | 10 月 25 日 |\n| 招聘 |  |  |\n\n有问题找小王。", &[]).unwrap();
    let notes = "# 周末计划\n\n周六上午去超市，买牛奶、鸡蛋、面包。\n\n周六下午 打扫房间 洗衣服 给妈妈打电话\n\n周日看一部电影。\n\n（这段是草稿，可以删掉）\n".as_bytes().to_vec();
    let crlf = "第一段：这周的工作很多。\r\n\r\n第二段：周三之前要交季度报告，需要和财务确认数字。\r\n\r\n第三段：周五团建。\r\n".as_bytes().to_vec();
    let budget = crate::youzi::drafts::tests::sample_xlsx();
    let f = |n: &str, b: &Vec<u8>, kb: bool| (n.to_string(), b.clone(), kb);
    vec![
        TbCase { name: "translate", files: vec![f("SA62_Week4_Report.docx", &report, false)], ask: "把这份周报翻译成中文，格式不要变".into() },
        TbCase { name: "translate-file", files: vec![f("SA62_Week4_Report.docx", &report, false)], ask: "把这份 Word 直接改成中文版，格式不要变".into() },
        TbCase { name: "format", files: vec![f("简历.docx", &resume, false)], ask: "简历里：第一段的第一句加粗；「其他」改成「兴趣爱好」；在「熟悉数据分析」那段后面加一段「英语：CET-6，能读英文文档」；删掉最后一段「以上信息真实有效」".into() },
        TbCase { name: "kb", files: vec![f("求职信.docx", &letter, true)], ask: "知识库里那封求职信，把开头的称呼改成「尊敬的招聘经理：」，结尾那句写得更正式一点".into() },
        TbCase { name: "table", files: vec![f("简历.docx", &resume, false)], ask: "把简历表格里 Figma 的程度改成熟练".into() },
        TbCase { name: "table-fill", files: vec![f("十月计划.docx", &plan, false)], ask: "表格里空着的负责人都填成我（张小柚），空着的截止日期都写 10 月 31 日".into() },
        TbCase { name: "long", files: vec![f("客户服务手册.docx", &manual, false)], ask: "把这份手册里所有的「客户」都改成「用户」".into() },
        TbCase { name: "create", files: vec![], ask: "帮我写一份东京三天的行程（每天上午、下午、晚上），存成 Word".into() },
        TbCase { name: "two", files: vec![f("简历.docx", &resume, false), f("求职信.docx", &letter, false)], ask: "求职信里的「三年产品经验」改成「三年多产品经验」".into() },
        TbCase { name: "md", files: vec![f("周末计划.md", &notes, false)], ask: "把周六下午那段改成列表，删掉最后那段草稿".into() },
        TbCase { name: "crlf", files: vec![f("周报.txt", &crlf, false)], ask: "第二段写得更口语一点".into() },
        TbCase { name: "followup", files: vec![f("求职信.docx", &letter, false)], ask: "求职信第二段写得更具体一点>>第三段也改一下，语气更自信".into() },
        TbCase { name: "advice", files: vec![f("简历.docx", &resume, false)], ask: "帮我看看这份简历有什么问题".into() },
        // Excel 工具箱: 预算 表 is 十月预算 (merged title), a header, 房租 / 水电 / 网费 with a shared formula and a 合计
        TbCase { name: "excel-cells", files: vec![f("十月预算.xlsx", &budget, false)], ask: "预算表里房租改成 3200，网费的日期改成 10 月 25 日".into() },
        TbCase { name: "excel-rows", files: vec![f("十月预算.xlsx", &budget, false)], ask: "在网费后面加一行：物业费 150，日期 10 月 28 日，两倍那一格照上面的公式算；再把水电那一行删掉".into() },
        TbCase { name: "excel-formula", files: vec![f("十月预算.xlsx", &budget, false)], ask: "合计下面加一行「平均」，用公式算房租、水电、网费三项金额的平均".into() },
        TbCase { name: "excel-kb", files: vec![f("十月预算.xlsx", &budget, true)], ask: "知识库里的十月预算，把网费的比例填成 5%".into() },
        TbCase { name: "excel-new", files: vec![], ask: "把东京三天的预算列成表存成 Excel：每天住宿、交通、吃饭各多少（日元），最后一行用公式算合计".into() },
        TbCase { name: "excel-read", files: vec![f("十月预算.xlsx", &budget, false)], ask: "这份预算一共多少钱？最贵的是哪一项？".into() },
    ]
}

/// The installed engine's Excel write tools, Word's and 文本工具箱's 柚子 gets (real-model harnesses).
fn add_engine_writes(tools: &mut Vec<serde_json::Value>) {
    // some may come with the skills already: a service refuses a name twice
    let have: HashSet<String> = tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect();
    let Some(cat) = skills::enginekit::carding_for_tests() else { return };
    let specs: Vec<engine_core::tool::ToolSpec> = cat.tools.iter().filter(|(e, s)| (e == "excel" && s.effects.writes != engine_core::tool::Writes::None) || ((e == "word" || e == "txt") && !skills::enginekit::BORROWS.contains(&s.name.as_str()))).map(|(_, s)| s.clone()).filter(|s| !have.contains(&s.name)).collect();
    tools.extend(engine_core::overrides::to_openai(&specs));
}

/// An engine card written whole (a new workbook saved in `dir`), as 写入文件 / 保存 do.
fn write_engine_card(p: &Connection, run_id: i64, dir: &std::path::Path) -> Result<work::FileEdit, String> {
    let cat = skills::enginekit::installed_for_tests().ok_or("没装 engine")?;
    let all: Vec<i64> = work::edit_of(p, run_id)?.map(|e| e.items.iter().map(|i| i.position).collect()).unwrap_or_default();
    let job = crate::youzi::drafts::job(p, run_id, &all)?.ok_or("不是引擎的卡片")?;
    let made = crate::youzi::drafts::replay(&cat, &job, skills::enginekit::app_and_ledger(crate::youzi::Mode::Mock), &|| false);
    let folder = dir.display().to_string();
    crate::youzi::drafts::finish(p, &crate::youzi::fileundo::Place::test(dir), &job, made, Some(&folder))
}

/// A document's paragraphs (Pomelo's reader).
fn docx_text(path: &str) -> String {
    match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crate::youzi::word::text(&b)) {
        Ok(text) => text,
        Err(e) => e,
    }
}

/// A table file's rows as 读文件 has them.
fn table_text(path: &str) -> String {
    let p = std::path::Path::new(path);
    match crate::youzi::office::read_table(p, "") {
        Ok(sheets) => crate::youzi::office::table_segments(&sheets, "", true).0.iter().map(|s| s.content.clone()).collect::<Vec<_>>().join("\n"),
        Err(e) => e,
    }
}

fn short(s: &str, n: usize) -> String {
    let one = s.replace('\n', "⏎");
    if one.chars().count() > n { format!("{}…", one.chars().take(n).collect::<String>()) } else { one }
}

fn run_toolbox_case(target: &Target, window: i64, dir: &std::path::Path, case: TbCase) {
    let here = dir.join(case.name);
    std::fs::create_dir_all(here.join("资料")).unwrap();
    let youzi = memory_db();
    let (mut ids, mut in_kb) = (vec![], vec![]);
    for (name, bytes, kb) in &case.files {
        let path = if *kb { here.join("资料").join(name) } else { here.join(name) };
        std::fs::write(&path, bytes).unwrap();
        if *kb {
            in_kb.push(skills::toolbox::Editable { name: format!("资料/{name}"), path: path.display().to_string(), from: "知识库 · 测试".into() });
        } else {
            let a = files::tests::add(&youzi, &here.join("store"), name, bytes);
            files::remember_source(&youzi, a, &path).unwrap();
            ids.push(a);
        }
    }
    let sources = reading::sources(&youzi, &[], &ids, &[]).unwrap();
    let mut editable = skills::toolbox::editable(&youzi, None, &sources, None, None);
    editable.extend(in_kb);
    let text = skills::toolbox::of_engine(&editable, "txt").next().is_some();
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.target = target.clone();
    h.materials = skills::files::materials(&sources);
    h.editable = editable;
    h.files_dir = Some(here.join("store").join("files"));
    h.place = crate::youzi::fileundo::Place::test(&here);
    let mut keys = vec![skills::BOOKS, skills::FILMS, skills::WORD, skills::EXCEL];
    if text {
        keys.push(skills::TEXT);
    }
    if !h.materials.is_empty() {
        keys.push(skills::FILES);
    }
    let all: Vec<&skills::Skill> = keys.iter().filter_map(|k| skills::skill(k)).collect();
    let mut tools = data::tools(&h.access);
    tools.extend(skills::tools(&all));
    add_engine_writes(&mut tools);
    let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
    let skilled = [skills::instructions(&all), skills::toolbox::files_note(&tools, &h.editable, "")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    let data_text = [data::instructions(data::tests::TODAY, &h.access, &tools.iter().map(tools::load::name).collect::<Vec<_>>()), act::instructions(&h.pomelo, &h.access, data::tests::TODAY).unwrap(), skilled].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    h.youzi = Some(youzi);
    let mut before = Request::default();
    for (turn, q) in case.ask.split(">>").enumerate() {
        let p = h.youzi.as_ref().unwrap();
        h.run_id = begin_run(p, None, q, "cloud:test", "Test").unwrap().run_id;
        let shown: Vec<reading::Source> = sources.iter().cloned().map(|mut s| { s.earlier = turn > 0; s }).collect();
        let prompt = reading::prompt(q, &shown);
        let request = Request { data: data_text.clone(), prompt: prompt.clone(), thinking, ..before.clone() };
        let messages = request.messages_with(0, &prompt);
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        (h.requests, h.content, h.reasoning, h.draft) = (vec![], String::new(), String::new(), None);
        h.recorded.borrow_mut().clear();
        let t = std::time::Instant::now();
        let counter = Counter::for_target(&h.target);
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
        println!("\n==================== [{}] {q}  ({:.1}s, {} requests, {r:?})", case.name, t.elapsed().as_secs_f64(), h.requests.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, short(&call.arguments, 160), a.label, a.state);
            if a.state != "ok" || std::env::var("POMELO_SHOW").as_deref() == Ok("1") {
                println!("      {}", short(&a.result, 400));
            }
        }
        println!("--- answer ({} chars reasoning)\n{}", h.reasoning.chars().count(), h.content.trim());
        let p = h.youzi.as_ref().unwrap();
        match work::edit_of(p, h.run_id).unwrap() {
            None => println!("--- no card"),
            Some(card) => {
                println!("--- card: {} {} ({} items)", card.kind, card.name, card.items.len());
                for it in &card.items {
                    println!("    第 {} 步 {}: {} ⟶ {}", it.step.unwrap_or(0), it.label.as_deref().unwrap_or(""), short(&it.before, 100), short(&it.after, 140));
                }
                match write_engine_card(p, h.run_id, &here) {
                    Err(e) => println!("    ✗ write failed: {e}"),
                    Ok(saved) if crate::youzi::drafts::fits_word(&saved.path) => println!("    written {}:\n{}", saved.path, docx_text(&saved.path)),
                    Ok(saved) if crate::youzi::drafts::fits_text(&saved.path) => println!("    written {}:\n{}", saved.path, std::fs::read_to_string(&saved.path).unwrap_or_default()),
                    Ok(saved) => println!("    written {}:\n{}", saved.path, table_text(&saved.path)),
                }
            }
        }
        let queries: Vec<data::Past> = h.recorded.borrow().iter().map(|r| data::Past { round: r.1 as i64, call: r.2.clone(), q: r.3.clone(), later: vec![] }).collect();
        before.history.push(Msg::new("user", q));
        if !queries.is_empty() {
            before.looked.push((before.history.len() - 1, queries));
        }
        before.history.push(Msg::new("assistant", &h.content));
    }
}

/// A real cloud model for the opt-in tests: POMELO_CLOUD_KEY_FILE=<a file holding the key>
/// [POMELO_CLOUD_SERVICE=deepseek|meta|openai|anthropic|google|aliyun] [POMELO_CLOUD_MODEL=<api model>]
/// [POMELO_CLOUD_WINDOW=<context>] [POMELO_CLOUD_MAX_OUT=<max output>]. Never the keychain.
pub(crate) fn cloud_target() -> Option<(Target, i64)> {
    let f = std::env::var("POMELO_CLOUD_KEY_FILE").ok()?;
    let key = std::fs::read_to_string(f).expect("the key file").trim().to_string();
    let mut m = crate::youzi::cloud::defaults().remove(0);
    use crate::youzi::cloud::Service;
    // its 思考强度: POMELO_CLOUD_EFFORTS=low,high,max [POMELO_CLOUD_DEFAULT_EFFORT=max]
    if let Ok(list) = std::env::var("POMELO_CLOUD_EFFORTS") {
        m.efforts = list.split(',').map(str::to_string).collect();
    }
    m.default_effort = std::env::var("POMELO_CLOUD_DEFAULT_EFFORT").ok();
    let service = match std::env::var("POMELO_CLOUD_SERVICE").as_deref() {
        Ok("meta") => Some(Service::Meta),
        Ok("openai") => Some(Service::OpenAi),
        Ok("anthropic") => Some(Service::Anthropic),
        Ok("google") => Some(Service::Google),
        Ok("aliyun") => Some(Service::Aliyun),
        _ => None,
    };
    if let Some(s) = service {
        m.service = s;
        (m.context_window, m.max_output_tokens) = (262_144, 32_768);
    }
    if let Ok(api) = std::env::var("POMELO_CLOUD_MODEL") {
        m.price = crate::youzi::cloud::defaults().into_iter().find(|d| d.api_model == api).and_then(|d| d.price);
        (m.id, m.name, m.api_model) = ("test".into(), api.clone(), api);
    }
    if let Some(w) = std::env::var("POMELO_CLOUD_WINDOW").ok().and_then(|w| w.parse().ok()) {
        m.context_window = w;
    }
    if let Some(n) = std::env::var("POMELO_CLOUD_MAX_OUT").ok().and_then(|w| w.parse().ok()) {
        m.max_output_tokens = n;
    }
    // a model that can't stop thinking (Muse) or can't think
    match std::env::var("POMELO_CLOUD_THINK").as_deref() {
        Ok("always") => m.thinking = crate::youzi::cloud::Think::Always,
        Ok("never") => m.thinking = crate::youzi::cloud::Think::Never,
        _ => {}
    }
    let w = m.context_window;
    Some((Target::Cloud { model: m, key }, w))
}

/// What this process has spent on cloud calls, for the opt-in tests to print (a model not in cloud.rs's list has no price).
pub(crate) fn spent() -> f64 {
    crate::youzi::bill::gauge().usd
}

/// `cloud_target` as a route (named "X"), asked with `level`.
pub(crate) fn cloud_route(level: crate::youzi::cloud::Level) -> Option<crate::youzi::Route> {
    let (target, window) = cloud_target()?;
    let think = target.billed().map(|m| m.thinking).unwrap_or_default();
    Some(crate::youzi::Route { target, model: "cloud:test".into(), name: "X".into(), window, think, level })
}

/// 查知识库's look with a real cloud model: a made-up page as a PNG in the 知识库; it should list,
/// look, and say what the image shows (see cloud_target for the switches).
///   POMELO_CLOUD_KEY_FILE=… cargo test real_kb_image -- --ignored --nocapture
#[test]
#[ignore]
fn real_kb_image() {
    let Some((target, window)) = cloud_target() else { return };
    let dir = crate::db::tests::temp_dir("real-kb-image");
    let pdf = dir.join("page.pdf");
    std::fs::write(&pdf, crate::youzi::pdf::tests::sample_pdf(&["The World This Week: the central bank held rates at 4.25%. A heatwave closed schools in Madrid."])).unwrap();
    let png = dir.join("The World This Week.png");
    assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(&pdf).arg("--out").arg(&png).output().unwrap().status.success());
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.target = target;
    h.kb_image = Some(png);
    let q = std::env::var("POMELO_ASK").unwrap_or_else(|_| "知识库里那张 The World This Week 的图片上写了什么？".into());
    let r = ask_in(&mut h, &q, window);
    println!("\n==================== {q} ({} requests, {r:?})", h.requests.len());
    for (_, round, call, a) in h.recorded.borrow().iter() {
        println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
    }
    println!("--- answer\n{}", h.content);
}

/// A picture of a few lines of English (a one-page PDF drawn by sips), as PNG bytes.
fn picture(dir: &std::path::Path, name: &str, lines: &[&str]) -> Vec<u8> {
    let stream: String = lines.iter().enumerate().map(|(i, l)| format!("BT /F1 16 Tf 24 {} Td ({l}) Tj ET\n", 270 - i as i64 * 26)).collect();
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 520 300] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    let (pdf, png) = (dir.join(format!("{name}.pdf")), dir.join(format!("{name}.png")));
    std::fs::write(&pdf, out).unwrap();
    assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(&pdf).arg("--out").arg(&png).output().unwrap().status.success());
    std::fs::read(&png).unwrap()
}

/// A zip with some parts changed and some added (a .docx / .pptx).
fn rezip(data: &[u8], change: impl Fn(&str, Vec<u8>) -> Vec<u8>, extra: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::{Read as _, Write as _};
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..zin.len() {
        let mut part = zin.by_index(i).unwrap();
        let name = part.name().unwrap().to_string();
        let mut bytes = vec![];
        part.read_to_end(&mut bytes).unwrap();
        w.start_file(name.as_str(), opts).unwrap();
        w.write_all(&change(&name, bytes)).unwrap();
    }
    for (name, bytes) in extra {
        w.start_file(*name, opts).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// An inline picture as Word writes one (`rid`: its relationship).
fn drawing(rid: &str, id: u32) -> String {
    format!(r#"<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="4953000" cy="2857500"/><wp:docPr id="{id}" name="Picture {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="image{id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4953000" cy="2857500"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#)
}

/// 读文件's images with a real cloud model: made-up pictures inside a Word file (two charts), a PowerPoint
/// file (a slide's picture) and a scanned PDF (no text at all). It should list, look, and say what they show.
///   POMELO_CLOUD_KEY_FILE=… [POMELO_IMG_CASE=docx,pptx,pdf] [POMELO_THINK=1] cargo test real_file_images -- --ignored --nocapture
#[test]
#[ignore]
fn real_file_images() {
    let out = std::env::var("POMELO_IMG_OUT").ok(); // only write the made-up files there (to try them in the app)
    let cloud = cloud_target();
    if cloud.is_none() && out.is_none() {
        return;
    }
    let dir = crate::db::tests::temp_dir("real-file-images");
    let sales = picture(&dir, "sales", &["Q3 sales by region (million CNY)", "North  4.2", "South  3.1", "West   2.7", "Total 10.0, up 18% from Q2"]);
    let staff = picture(&dir, "staff", &["Headcount by team, end of Q3", "Product 12", "Engineering 31", "Sales 9"]);
    let roadmap = picture(&dir, "roadmap", &["Roadmap 2027", "Jan: public beta", "Apr: payments", "Sep: launch in Japan"]);
    picture(&dir, "receipt", &["Receipt No. 58213   2026-10-28", "Coffee beans  2 x 68.00", "Milk          1 x 12.50", "Total CNY 148.50   Paid by card"]);
    // Word: our own document with two pictures, each after the paragraph that introduces it
    let md = "# 季度报告\n\n下面是第三季度各区域的销售额。\n\n[图一]\n\n各团队的人数见下图。\n\n[图二]\n\n下一季度的计划另附。";
    let base = crate::youzi::word::markdown_to_docx(md, &[]).unwrap();
    let docx = rezip(
        &base,
        |name, bytes| {
            let text = String::from_utf8_lossy(&bytes).to_string();
            match name {
                "word/document.xml" => {
                    let mut t = text;
                    for (mark, rid, id) in [("[图一]", "rIdPic1", 101), ("[图二]", "rIdPic2", 102)] {
                        let at = t.find(mark).unwrap();
                        let end = at + t[at..].find("</w:r>").unwrap() + "</w:r>".len();
                        t.insert_str(end, &drawing(rid, id));
                        t = t.replacen(mark, "", 1);
                    }
                    t.into_bytes()
                }
                "word/_rels/document.xml.rels" => text.replace("</Relationships>", r#"<Relationship Id="rIdPic1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rIdPic2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image2.png"/></Relationships>"#).into_bytes(),
                "[Content_Types].xml" if !text.contains(r#"Extension="png""#) => text.replacen("<Default ", r#"<Default Extension="png" ContentType="image/png"/><Default "#, 1).into_bytes(),
                _ => bytes,
            }
        },
        &[("word/media/image1.png", &sales), ("word/media/image2.png", &staff)],
    );
    // PowerPoint: slide 1 words only, slide 2 a title and a picture
    let sld = |body: &str| format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree>{body}</p:spTree></p:cSld></p:sld>"#);
    let title = |t: &str| format!(r#"<p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp>"#);
    let s1 = sld(&title("柚子科技 · 2026 年度回顾"));
    let s2 = sld(&format!(r#"{}<p:pic><p:blipFill><a:blip r:embed="rId2"/></p:blipFill></p:pic>"#, title("明年的路线图")));
    let rels2 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#;
    let pptx = {
        use std::io::Write as _;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, bytes) in [("ppt/slides/slide1.xml", s1.as_bytes()), ("ppt/slides/slide2.xml", s2.as_bytes()), ("ppt/slides/_rels/slide2.xml.rels", rels2.as_bytes()), ("ppt/media/image1.png", &roadmap[..])] {
            w.start_file(name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    // a scanned PDF: the receipt as an image, no text
    let png = dir.join("receipt.png");
    let scan = dir.join("收据扫描.pdf");
    assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "pdf"]).arg(&png).arg("--out").arg(&scan).output().unwrap().status.success());
    let scan = std::fs::read(&scan).unwrap();
    let cases: Vec<(&str, &str, Vec<u8>, &str)> = vec![
        ("docx", "季度报告.docx", docx, "报告里两张图分别讲了什么？各区域的销售额和各团队的人数是多少？"),
        ("pptx", "年度回顾.pptx", pptx, "幻灯片里路线图那页，明年各个月份计划做什么？"),
        ("pdf", "收据扫描.pdf", scan, "这张收据一共多少钱？买了什么？"),
    ];
    if let Some(out) = out {
        let out = std::path::Path::new(&out);
        for (_, name, bytes, _) in &cases {
            std::fs::write(out.join(name), bytes).unwrap();
        }
        std::fs::write(out.join("十月预算.xlsx"), crate::youzi::drafts::tests::sample_xlsx()).unwrap();
        return;
    }
    let (target, window) = cloud.unwrap();
    let pick = std::env::var("POMELO_IMG_CASE").unwrap_or_else(|_| "all".into());
    let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
    for (case, name, bytes, q) in cases.into_iter().filter(|c| pick == "all" || pick.split(',').any(|p| p == c.0)) {
        let here = dir.join(case);
        let youzi = memory_db();
        let a = files::tests::add(&youzi, &here, name, &bytes);
        let sources = reading::sources(&youzi, &[], &[a], &[]).unwrap();
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.target = target.clone();
        h.materials = skills::files::materials(&sources);
        let note = skills::files::images_note(&youzi, &here.join("files"), &h.materials);
        h.youzi = Some(youzi);
        h.files_dir = Some(here.join("files"));
        let all = vec![skills::skill(skills::FILES).unwrap()];
        let tools = skills::tools(&all);
        let prompt = reading::prompt(q, &sources);
        let request = Request { data: format!("{}\n{note}", skills::instructions(&all)), prompt: prompt.clone(), thinking, ..Request::default() };
        let messages = request.messages_with(0, &prompt);
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        let counter = Counter::for_target(&h.target);
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
        println!("\n==================== [{case}] {q}  ({:.1}s, {} requests, {r:?})\nnote: {note}", t.elapsed().as_secs_f64(), h.requests.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
        }
        println!("--- answer (cites {:?})\n{}", cite::cited(&h.content, &h.sources.0), h.content.trim());
    }
}

/// PDF 工具箱 with a real cloud model on engine-pdf's 10-page sample (text, scans on pages 2 and 5, blank pages, a
/// picture on 6, a formula on 8): a scan, 繁體 and a sentence across lines found, a page looked at, and Mathpix on
/// one page for real with POMELO_MATHPIX_KEY_FILE (the engine's spend rule; real uploads go into the shared ledger
/// as 「Pomelo（测试）」). Prints each call, the answer and the pages it cites.
///   POMELO_CLOUD_KEY_FILE=… [POMELO_MATHPIX_KEY_FILE=…] [POMELO_PDF_CASE=scan,trad,lines,look,mathpix] cargo test real_pdf_toolkit -- --ignored --nocapture
#[test]
#[ignore]
fn real_pdf_toolkit() {
    let Some((target, window)) = cloud_target() else { return };
    let dir = crate::db::tests::temp_dir("real-pdf-toolkit");
    let bytes = engine_pdf::samples::Sample::Mixed.generate().unwrap();
    let cases = [
        ("scan", "样本里扫描的那页中文，早上几点有列车驶过北面的山脊？站里的时钟慢了几分钟？"),
        ("trad", "樣本裡「觀測站編號」寫在哪一頁？編號是什麼？"),
        ("lines", "英文里 “with the morning tide. The keeper records” 这句话在第几页？说的是什么？"),
        ("look", "样本第 6 页是一张图，图上画的是什么？"),
        ("mathpix", "样本第 8 页是公式，自带的文字读不准：用 Mathpix 识别第 8 页，把公式写出来。"),
    ];
    let pick = std::env::var("POMELO_PDF_CASE").unwrap_or_else(|_| "all".into());
    for (case, q) in cases.into_iter().filter(|c| pick == "all" || pick.split(',').any(|p| p == c.0)) {
        let here = dir.join(case);
        let youzi = memory_db();
        let a = files::tests::add(&youzi, &here, "样本.pdf", &bytes);
        let sources = reading::sources(&youzi, &[], &[a], &[]).unwrap();
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.target = target.clone();
        h.materials = skills::files::materials(&sources);
        h.youzi = Some(youzi);
        h.files_dir = Some(here.join("files"));
        let all = vec![skills::skill(skills::PDF).unwrap()];
        let tools = skills::tools(&all);
        let prompt = reading::prompt(q, &sources);
        let request = Request { data: skills::instructions(&all), prompt: prompt.clone(), ..Request::default() };
        let messages = request.messages_with(0, &prompt);
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        let counter = Counter::for_target(&h.target);
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
        println!("\n==================== [{case}] {q}  ({:.1}s, {} requests, {} images, {r:?})", t.elapsed().as_secs_f64(), h.requests.len(), h.images.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
        }
        let cited: Vec<String> = cite::cited(&h.content, &h.sources.0).iter().filter_map(|n| h.sources.0.iter().find(|s| s.n == *n)).map(|s| format!("[{}] {} (page {:?}, label {:?})", s.n, s.title, s.pdf_page, s.pdf_label)).collect();
        println!("--- answer (cites {cited:?})\n{}", h.content.trim());
    }
    println!("\n花费 ${:.4}", spent());
}

/// A 定时任务 with a real model, as `lookup_plan` gives it one: read-only data, 联网搜索
/// (simulated pages unless POMELO_REAL_WEB=1), Word / Excel 工具箱 that only propose. Prints what it called, the
/// answer and the card it left (a new workbook is saved in a temp folder and read back).
///   POMELO_CLOUD_KEY_FILE=… [POMELO_ASK=<the task's prompt>] [POMELO_THINK=1] cargo test real_schedule -- --ignored --nocapture
#[test]
#[ignore]
fn real_schedule() {
    let Some((target, window)) = cloud_target() else { return };
    let q = std::env::var("POMELO_ASK").unwrap_or_else(|_| "联网查一下这周有什么值得关注的科技新闻，挑 5 条整理成表（日期、标题、一句话摘要、来源），存成 Excel。".into());
    let access = data::Access { cloud: true, cloud_allowed: data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect(), ..data::Access::default() };
    let mut h = TestHost::new(made_up_db(), access);
    h.target = target;
    let youzi = memory_db();
    h.run_id = begin_run(&youzi, None, &q, "cloud:test", "Test").unwrap().run_id;
    h.youzi = Some(youzi);
    let all: Vec<&skills::Skill> = [skills::BOOKS, skills::FILMS, skills::WEB, skills::WORD, skills::EXCEL].iter().filter_map(|k| skills::skill(k)).collect();
    let mut tools = data::tools(&h.access);
    tools.retain(|t| !t["function"]["name"].as_str().is_some_and(|n| tools::handler(n) == Some(tools::Handler::Act)));
    tools.extend(skills::tools(&all));
    add_engine_writes(&mut tools);
    let skilled = [skills::instructions(&all), skills::toolbox::files_note(&tools, &[], "")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    let data_text = [data::instructions(data::tests::TODAY, &h.access, &tools.iter().map(tools::load::name).collect::<Vec<_>>()), skilled].join("\n\n");
    let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
    let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
    let request = Request { system: crate::youzi::schedule::note("科技周报", &rule, &format!("{} 09:00", data::tests::TODAY)), data: data_text, prompt: q.clone(), thinking, ..Request::default() };
    h.question = q.clone();
    let messages = request.messages_with(0, &q);
    let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
    let counter = Counter::for_target(&h.target);
    let t = std::time::Instant::now();
    let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
    println!("\n==================== {q}  ({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
    for (_, round, call, a) in h.recorded.borrow().iter() {
        println!("  [{round}] {} {} → {} ({})", call.name, short(&call.arguments, 200), a.label, a.state);
    }
    println!("--- answer ({} chars reasoning, cites {:?})\n{}", h.reasoning.chars().count(), cite::cited(&h.content, &h.sources.0), h.content.trim());
    assert!(h.proposals.is_empty(), "a 定时任务 proposes no records");
    let p = h.youzi.as_ref().unwrap();
    match work::edit_of(p, h.run_id).unwrap() {
        None => println!("--- no card"),
        Some(card) => {
            println!("--- card: {} {} ({})\n{}", card.kind, card.name, card.state, card.items.first().map(|i| i.after.as_str()).unwrap_or(""));
            let dir = crate::db::tests::temp_dir("real-schedule");
            if card.kind == work::NEW_EXCEL {
                let saved = write_engine_card(p, h.run_id, &dir).unwrap();
                println!("    saved {}\n{}", saved.path, table_text(&saved.path));
            } else if card.kind == work::NEW_WORD {
                let saved = write_engine_card(p, h.run_id, &dir).unwrap();
                println!("    saved {}\n{}", saved.path, docx_text(&saved.path));
            }
        }
    }
}

/// Word 工具箱 (the engine's) / Excel 工具箱 / 文本工具箱 with a real model on made-up files in a temp folder (each case a
/// conversation): what it called, the card, and the file after writing all of the card.
///   POMELO_CLOUD_KEY_FILE=<a file holding the key> [POMELO_CLOUD_MODEL=<api model>]  (DeepSeek)
///   [POMELO_TB_CASE=translate,kb,…] [POMELO_THINK=1] [POMELO_SHOW=1]
///   cargo test real_toolbox -- --ignored --nocapture
#[test]
#[ignore]
fn real_toolbox() {
    let (target, window) = if let Some(t) = cloud_target() {
        t
    } else if std::env::var("POMELO_TB_MOCK").as_deref() == Ok("1") {
        (Target::Mock { thinking: false, bill: None }, context::MOCK_WINDOW)
    } else {
        return;
    };
    let pick = std::env::var("POMELO_TB_CASE").unwrap_or_else(|_| "all".into());
    let dir = crate::db::tests::temp_dir("real-toolbox");
    println!("files in {}", dir.display());
    for case in toolbox_cases(&dir) {
        if pick == "all" || pick.split(',').any(|p| p == case.name) {
            run_toolbox_case(&target, window, &dir, case);
        }
    }
    println!("\n花费 ${:.4}", spent());
}

/// 「我关于租房记过什么」: 柚子 searches across modules, the results are numbered and the answer cites them.
#[test]
fn a_search_numbers_what_it_found_and_the_answer_cites_it() {
    let pomelo = crate::db::tests::memory_db();
    pomelo.execute_batch(
        "INSERT INTO notes (content, created_at) VALUES ('周末去看了两套租房的公寓，押一付三', '2026-10-01T01:00:00.000Z'), ('读完了一本小说', '2026-10-02T01:00:00.000Z');
             INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1);
             INSERT INTO todo_tasks (group_id, title, sort_order) VALUES (1, '续签租房合同', 1);",
    )
    .unwrap();
    let mut h = TestHost::new(pomelo, data::Access::default());
    ask(&mut h, "我关于租房记过什么").unwrap();
    let rec = h.recorded.borrow();
    let (_, _, call, q) = &rec[0];
    assert_eq!((call.name.as_str(), call.arguments.as_str(), q.state.as_str()), (cite::SEARCH, r#"{"query":"租房"}"#, "ok"));
    assert_eq!(q.label, "搜索「租房」· 2 条");
    assert!(q.result.contains("[1] ") && q.result.contains("[2] ") && q.result.contains("押一付三"), "{}", q.result);
    assert_eq!(h.sources.0.len(), 2);
    assert!(h.sources.0.iter().all(|s| s.kind == "record" && s.module.is_some()));
    assert!(h.content.contains("[1][2]"), "{}", h.content);
    assert_eq!(cite::cited(&h.content, &h.sources.0), [1, 2]);
    // reading one in full
    let n = h.sources.0.iter().find(|s| s.record_kind.as_deref() == Some("task")).unwrap().n;
    let a = cite::read_with(&h.access, &h.sources, &format!(r#"{{"n":{n}}}"#), 2000, |_, kind, id| data::record_text(&h.pomelo, data::tests::TODAY, &data::PageRef { kind: kind.into(), id }).map(|(_, t, _)| t));
    assert!(a.state == "ok" && a.text.contains("续签租房合同") && a.text.contains("生活"), "{a:?}");
    assert_eq!(cite::read_with(&h.access, &h.sources, r#"{"n":9}"#, 2000, |_, _, _| Ok(String::new())).state, "failed");
    // a hidden module is neither found nor read
    let hidden = data::Access { hidden: vec!["notes".into()], ..data::Access::default() };
    let note = h.sources.0.iter().find(|s| s.module.as_deref() == Some("notes")).unwrap().n;
    assert_eq!(cite::read_with(&hidden, &h.sources, &format!(r#"{{"n":{note}}}"#), 2000, |_, _, _| Ok("x".into())).state, "blocked");
}

#[test]
fn merged_tools_route_old_calls_and_refuse_media_by_kind() {
    let pomelo = crate::db::tests::memory_db();
    let mut h = TestHost::new(pomelo, data::Access { cloud: true, cloud_allowed: vec!["books".into(), "films".into(), data::FIN_FLOW.into()], hidden: vec!["films".into()], ..Default::default() });
    h.script = vec![
        ToolCall { id: "b".into(), name: "pomelo_books".into(), arguments: r#"{"view":"list"}"#.into() },
        ToolCall { id: "f".into(), name: data::MEDIA_TOOL.into(), arguments: r#"{"kind":"films","view":"list"}"#.into() },
        ToolCall { id: "g".into(), name: data::MEDIA_TOOL.into(), arguments: r#"{"kind":"games","view":"list"}"#.into() },
        ToolCall { id: "x".into(), name: data::MEDIA_TOOL.into(), arguments: r#"{"kind":"finance","view":"list"}"#.into() },
        ToolCall { id: "w".into(), name: act::ADD_ENTRY.into(), arguments: r#"{"amount":35,"note":"午饭"}"#.into() },
    ];
    ask(&mut h, "查书影游，记午饭 35").unwrap();
    let rec = h.recorded.borrow();
    assert_eq!(rec[0].2.name, data::MEDIA_TOOL);
    assert_eq!(rec[0].3.module.as_deref(), Some("books"));
    assert_eq!(rec[0].3.state, "ok");
    assert!(rec[1].3.result.contains("隐藏了") && rec[2].3.result.contains("不发给云端模型"));
    assert_eq!(rec[3].3.state, "failed");
    assert_eq!(rec[4].2.name, "pomelo_write_entry");
    assert_eq!(h.proposals[0].tool, act::ADD_ENTRY);
}

/// 「午饭 35」: 柚子 proposes (a card, nothing written, not a 「查了」); a cloud model is refused.
#[test]
fn writing_is_proposed_into_a_card_and_refused_for_the_cloud() {
    let pomelo = crate::db::tests::memory_db();
    pomelo.execute_batch("INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1);").unwrap();
    let mut h = TestHost::new(pomelo, data::Access::default());
    ask(&mut h, "午饭 35，昨天打车 20").unwrap();
    assert_eq!(h.proposals.len(), 2, "{}", h.content);
    let patch = |p: &act::Proposal| match &p.choices[0].op {
        act::Op::AddEntry { patch } => patch.clone(),
        act::Op::Record { calls, .. } => calls[0].clone(),
        other => panic!("{other:?}"),
    };
    let (lunch, taxi) = (&h.proposals[0], &h.proposals[1]);
    assert_eq!((patch(lunch)["amount"].as_i64(), patch(lunch)["day"].as_str()), (Some(3500), Some(data::tests::TODAY)));
    assert_eq!(lunch.choices[0].title, "10/12 午饭 ¥35");
    assert!(lunch.choices[0].fields.iter().any(|f| f.label == "分类" && f.after == "餐饮"));
    assert_eq!(patch(taxi)["day"].as_str(), Some(crate::modules::common::add_days(data::tests::TODAY, -1).as_str()));
    assert!(h.content.contains("确认卡片"), "{}", h.content);
    assert_eq!(h.pomelo.query_row("SELECT count(*) FROM fin_entries", [], |r| r.get::<_, i64>(0)).unwrap(), 0);

    ask(&mut h, "提醒我下周五前交开题报告").unwrap();
    let t = patch(h.proposals.last().unwrap());
    assert_eq!((t["name"].as_str(), t["due_date"].as_str()), (Some("交开题报告"), Some("2026-10-23")));
    // an edit nothing fits: told to ask
    ask(&mut h, "把晚饭改成 40").unwrap();
    assert!(h.content.contains("没找到") && h.content.contains("请问 Elen"), "{}", h.content);

    let cloud = data::Access { cloud: true, cloud_allowed: vec!["todo".into()], ..data::Access::default() };
    let mut h = TestHost::new(crate::db::tests::memory_db(), cloud);
    ask(&mut h, "午饭 35").unwrap();
    assert!(h.proposals.is_empty());
    assert!(h.content.starts_with("钱来钱往 · 收支不发给云端，这次不能记"), "{}", h.content);
}

/// 柚子 searches the web when the question needs it, its pages numbered; checks a book with 书单检索; a 新书影 takes
/// the lookup's creator and country.
#[test]
fn skills_are_used_on_their_own() {
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    ask(&mut h, "上网搜一下 台风路径").unwrap();
    let (first, opts) = &h.requests[0];
    assert_eq!(first.last().unwrap().content, "上网搜一下 台风路径"); // nothing searched up front
    assert!(opts.tools.iter().any(|t| t["function"]["name"] == "web_tavily"));
    let rec = h.recorded.borrow();
    assert_eq!((rec[0].2.name.as_str(), rec[0].2.arguments.as_str(), rec[0].3.module.as_deref()), ("web_tavily", r#"{"query":"台风路径"}"#, Some(data::WEB)));
    // mock mode's search says what one basic Tavily search costs
    assert_eq!(rec[0].3.label, "联网搜索「台风路径」· 3 条 · $0.008");
    assert!(h.sources.0.iter().all(|s| s.kind == "web" && s.url.is_some()) && h.sources.0.len() == 3);
    drop(rec);

    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    ask(&mut h, "查一下《三体》的作者").unwrap();
    assert!(h.requests[0].0[0].content.contains("支持检索的书影逐部用 pomelo_find_work 核对后再推荐"));
    assert_eq!(h.recorded.borrow()[0].3.label, "书单检索「三体」 · 查到 1 个");
    assert_eq!(h.sources.0[0].url.as_deref(), Some("https://openlibrary.org/works/OL17267881W"));

    // a 新书影: author, country and 类型 from the lookup
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    ask(&mut h, "想读《三体》").unwrap();
    let p = h.proposals.last().expect("a card");
    let f = |l: &str| p.choices[0].fields.iter().find(|x| x.label == l).map(|x| x.after.clone());
    assert_eq!((f("作者").as_deref(), f("国家").as_deref(), f("类型").as_deref()), (Some("刘慈欣"), Some("中国"), Some("虚构")));
}

#[test]
fn a_reply_looks_things_up_then_answers() {
    let pomelo = crate::db::tests::memory_db();
    data::tests::seed_jobs(&pomelo);
    let mut h = TestHost::new(pomelo, data::Access::default());
    ask(&mut h, "这周该跟进哪些投递").unwrap();
    let rec = h.recorded.borrow();
    assert_eq!(rec.len(), 1);
    let (position, round, call, q) = &rec[0];
    assert_eq!((*position, *round, call.name.as_str(), q.state.as_str()), (0, 1, "pomelo_jobs", "ok"));
    assert_eq!(q.label, "投石问路 · 该跟进的投递（1 份，本周还有 1 份）");
    // the second request carries the call and its result; the answer quotes it
    assert_eq!(h.requests.len(), 2);
    let second = &h.requests[1].0;
    let n = second.len();
    assert_eq!((second[n - 2].role.as_str(), second[n - 2].tool_calls.len()), ("assistant", 1));
    assert_eq!((second[n - 1].role.as_str(), second[n - 1].tool_call_id.as_deref()), ("tool", Some(call.id.as_str())));
    assert!(second[n - 1].content.contains("甲公司"));
    assert!(h.content.contains("模拟回答") && h.content.contains("现在该跟进 1 份"), "{}", h.content);
    assert!(second[0].content.contains("【查数据】"));
}

#[test]
fn a_cloud_model_is_told_what_it_cannot_see() {
    let pomelo = crate::db::tests::memory_db();
    data::tests::seed_finance(&pomelo);
    let access = data::Access { cloud: true, cloud_allowed: vec!["jobs".into()], ..Default::default() };
    let mut h = TestHost::new(pomelo, access);
    ask(&mut h, "总资产这半年怎么变的").unwrap();
    let q = &h.recorded.borrow()[0].3;
    assert_eq!((q.state.as_str(), q.label.as_str()), ("blocked", "钱来钱往 · 不发给云端，没看"));
    assert!(!h.requests[1].0.iter().any(|m| m.content.contains("¥")), "no amount reaches the cloud model");
    assert!(h.content.starts_with("钱来钱往不发给云端，这部分没看。"), "{}", h.content);
}

/// PDF 工具箱: an attached PDF found by pdf_find, cited by its physical page with the boxes; a model that can't see images reads it
/// without page images.
#[test]
fn an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page() {
    let dir = crate::db::tests::temp_dir("chat-pdf");
    let youzi = memory_db();
    let a = files::tests::add(&youzi, &dir, "合同.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Lease terms overview", "Deposit returned within seven days"]));
    let sources = reading::sources(&youzi, &[], &[a], &[]).unwrap();
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.materials = skills::files::materials(&sources);
    h.youzi = Some(youzi);
    h.files_dir = Some(dir.join("files"));
    h.script = vec![ToolCall { id: "p1".into(), name: "pdf_find".into(), arguments: r#"{"file":"合同.pdf","query":"returned within"}"#.into() }];
    ask(&mut h, "押金几天退？").unwrap();
    let (state, label) = { let r = h.recorded.borrow(); (r[0].3.state.clone(), r[0].3.label.clone()) };
    assert_eq!((state.as_str(), label.as_str()), ("ok", "PDF · 在《合同.pdf》里找 · 1 处"));
    let hit = h.sources.0.iter().find(|s| s.pdf_page.is_some()).unwrap();
    assert_eq!((hit.pdf_page, hit.artifact_id, hit.title.as_str()), (Some(2), Some(a), "合同.pdf · 第 2 页"));
    assert!(hit.pdf_rects.as_ref().is_some_and(|r| !r.is_empty()));
    let tool = h.requests[1].0.iter().rev().find(|m| m.role == "tool").unwrap();
    assert!(tool.content.contains(&format!("第 1 处（第 2 页）[{}]", hit.n)), "{}", tool.content);
    // the mock can't see images: pdf_read goes without images, pdf_render is refused
    h.script = vec![ToolCall { id: "p2".into(), name: "pdf_read".into(), arguments: r#"{"file":"合同.pdf","pages":[2]}"#.into() }, ToolCall { id: "p3".into(), name: "pdf_render".into(), arguments: r#"{"file":"合同.pdf","page":2}"#.into() }];
    let before = h.recorded.borrow().len();
    ask(&mut h, "第二页写了什么").unwrap();
    let rec = h.recorded.borrow();
    assert_eq!((rec[before].3.state.as_str(), rec[before + 1].3.state.as_str()), ("ok", "failed"));
    assert!(h.images.is_empty());
}

/// 查知识库's look: the image goes in a user message after the round's results, then the answer.
#[test]
fn an_image_looked_at_follows_the_results() {
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.script = vec![ToolCall { id: "k1".into(), name: skills::KB_TOOL.into(), arguments: r#"{"view":"look","file":"白板.png"}"#.into() }];
    ask(&mut h, "知识库里的白板照片写了什么").unwrap();
    let sent = &h.requests[1].0;
    let n = sent.len();
    assert_eq!((sent[n - 2].role.as_str(), sent[n - 1].role.as_str(), sent[n - 1].images.len()), ("tool", "user", 1), "{sent:?}");
    assert!(sent[n - 1].content.contains("1 张图片"));
    // the window counts it
    assert!(h.requests[1].1.max_tokens.unwrap() <= h.requests[0].1.max_tokens.unwrap() - IMAGE_TOKENS);
}

#[test]
fn asking_me_goes_on_with_my_answer_and_takes_no_lookup_round() {
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.with_ask = true;
    ask(&mut h, "问我测试").unwrap();
    // the card's round, then the answer with what I said (first option of each, TestHost)
    assert_eq!(h.requests.len(), 2);
    let tool = h.requests[1].0.last().unwrap();
    assert_eq!(tool.role, "tool");
    assert!(tool.content.starts_with(ask::ANSWER_HEAD) && tool.content.contains("→ 简单做") && tool.content.contains("→ 是"));
    assert!(h.content.contains("收到了你的回答") && h.content.contains("简单做"));
    // not offered: no question, an ordinary answer
    let mut plain = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    ask(&mut plain, "问我测试").unwrap();
    assert_eq!(plain.requests.len(), 1);
    // asks take no lookup round; a broken one does (it can't loop for ever)
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.with_ask = true;
    let good = ToolCall { id: "a".into(), name: ask::TOOL.into(), arguments: r#"{"questions":[{"question":"对吗？","kind":"judge"}]}"#.into() };
    let bad = ToolCall { id: "b".into(), name: ask::TOOL.into(), arguments: "不是 JSON".into() };
    h.rounds = std::iter::repeat_n(good, 6).chain(std::iter::repeat_n(bad, 20)).collect();
    ask_in(&mut h, "随便", context::MOCK_WINDOW * 2).unwrap();
    // six asks, then the usual rounds, then it must answer
    assert!(h.requests.iter().take(6 + data::MAX_ROUNDS).all(|(_, o)| !o.no_calls && o.tools.iter().any(|t| t["function"]["name"] == ask::TOOL)));
    assert!(h.requests.len() <= 6 + data::MAX_ROUNDS + 2 && h.requests.last().unwrap().1.no_calls);
}

#[test]
fn at_most_so_many_rounds_then_it_must_answer() {
    let pomelo = crate::db::tests::memory_db();
    let mut h = TestHost::new(pomelo, data::Access::default());
    h.greedy = true;
    // room for every round (the limit is what's tested, not the window)
    ask_in(&mut h, "随便", context::MOCK_WINDOW * 4).unwrap();
    assert_eq!(h.requests.len(), data::MAX_ROUNDS + 2);
    assert!(h.requests[..data::MAX_ROUNDS].iter().all(|(_, o)| !o.no_calls && !o.tools.is_empty()));
    // each round's reasoning blocks go back with its calls (OpenRouter: Gemini's thought signatures)
    let sent: Vec<String> = h.requests[2].0.iter().filter(|m| !m.tool_calls.is_empty()).map(|m| m.reasoning_details[0]["data"].as_str().unwrap().to_string()).collect();
    assert_eq!(sent, ["sig1", "sig2"]);
    // then a round for writing only — proposals and the toolboxes (the lookup it still asks for is
    // turned away), then the answer
    let last_call = &h.requests[data::MAX_ROUNDS].1;
    let names: Vec<&str> = last_call.tools.iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert!(!last_call.no_calls && names.iter().all(|n| tools::handler(n) == Some(tools::Handler::Act) || skills::enginekit::writes(n) || skills::qbank::is_tool(n)) && !names.is_empty(), "{names:?}");
    assert!(h.requests[data::MAX_ROUNDS + 1].1.no_calls);
    let reminder = Msg::new("user", "查的次数用完了，现在就回答，不要再调用工具。");
    let sent = &h.requests.last().unwrap().0;
    assert_eq!(sent.last(), Some(&reminder));
    assert_eq!(sent[sent.len() - 2].role, "tool");
    assert!(h.requests.iter().all(|(msgs, opts)| msgs.contains(&reminder) == opts.no_calls));
    let rec = h.recorded.borrow();
    assert_eq!(rec.iter().map(|r| r.0).collect::<Vec<_>>(), (0..=data::MAX_ROUNDS).collect::<Vec<_>>());
    assert_eq!(rec[data::MAX_ROUNDS].3.label, "不能再查了");
    // calls without an id get one (letters / digits, 9 long)
    assert!(rec.iter().all(|r| r.2.id.len() == 9 && r.2.id.chars().all(|c| c.is_ascii_alphanumeric())));
    // the reply's cap shrinks as results come in
    let caps: Vec<i64> = h.requests.iter().map(|(_, o)| o.max_tokens.unwrap()).collect();
    assert!(caps.windows(2).all(|w| w[1] < w[0]), "{caps:?}");
}

#[test]
fn a_service_without_tools_gets_the_question_again() {
    let pomelo = crate::db::tests::memory_db();
    let mut h = TestHost::new(pomelo, data::Access::default());
    h.reject_tools = true;
    ask(&mut h, "你好").unwrap();
    assert_eq!(h.requests.len(), 2);
    assert!(h.requests[1].1.tools.is_empty());
    assert!(!h.requests[1].0.iter().any(|m| m.content.contains("【查数据】")));
    assert_eq!(h.recorded.borrow()[0].3.state, "unsupported");
    assert!(h.content.contains("排版自检"));
}

#[test]
fn renamed_titles_are_kept() {
    let c = memory_db();
    let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
    c.execute("UPDATE sessions SET title = '我的', title_source = 'user'", []).unwrap();
    reply(&c, &b, "a");
    begin_run(&c, Some(b.session_id), "另一个问题", "local:x", "X").unwrap();
    assert_eq!(listed_titles(&c)[0], "我的");
}
/// DevJanitor's Agent on 备份 with a real model, against the fake Mac and drive in a temp folder (nothing real
/// is read): the automatic look's question, what it looked at, its cards (each checked the way the App does), and
/// which of the clues it acted on. Opt-in:
///   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_MODEL=…] [POMELO_THINK=1]
///   cargo test real_backup_look -- --ignored --nocapture
#[test]
#[ignore]
fn real_backup_look() {
    use crate::youzi::assistants::janitor::{self as jn, agent as ja, backup};
    let Some((target, window)) = cloud_target() else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    struct JanitorHost {
        target: Target,
        j: jn::Janitor,
        bs: backup::Settings,
        cards: Vec<ja::Card>,
        calls: std::cell::RefCell<Vec<(usize, String, String, String)>>,
        content: String,
        reasoning: String,
    }
    const SITE: &str = "/Users/me/Documents/Forge/personal-website";
    impl Host for JanitorHost {
        async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
            let mut r = Round::default();
            let res = provider::stream(self.target.clone(), messages, opts, |e| match e {
                Event::Content(t) => r.content.push_str(&t),
                Event::Reasoning(t) => r.reasoning.push_str(&t),
                Event::ToolCalls(c) => r.calls = c,
                // (Gemini refuses the next request without its calls' signatures)
                Event::ReasoningDetails(d) => r.details = d,
                _ => {}
            })
            .await;
            self.content.push_str(&r.content);
            self.reasoning.push_str(&r.reasoning);
            (res, r)
        }
        async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
            let failed = |label: &str, e: String| data::Answer { module: None, label: label.into(), state: "failed", text: format!("没提议成：{e}"), records: vec![] };
            match call.name.as_str() {
                ja::LOOK => ja::look_with(&self.j, &Default::default(), &[], SITE, &call.arguments, budget),
                ja::RUN => ja::run_readonly_with(&self.j, &call.arguments, budget),
                backup::look::BACKUP => backup::look::tool_with(&self.j, &self.bs, &call.arguments, budget),
                n if backup::cards::is_tool(n) => match backup::cards::build(&self.j, &self.bs, n, &call.arguments) {
                    Ok(c) => {
                        let a = ja::proposed(&c);
                        self.cards.push(c);
                        a
                    }
                    Err(e) => failed("DevJanitor · 没提议成", e),
                },
                n if ja::is_proposal(n) => match ja::build_card(&self.j, SITE, n, &call.arguments) {
                    Ok(c) => {
                        let a = ja::proposed(&c);
                        self.cards.push(c);
                        a
                    }
                    Err(e) => failed("DevJanitor · 没提议成", e),
                },
                other => data::Answer { module: None, label: "没有这个工具".into(), state: "failed", text: format!("没有 {other}"), records: vec![] },
            }
        }
        fn record(&self, _position: usize, round: usize, call: &ToolCall, q: Query) {
            self.calls.borrow_mut().push((round, call.name.clone(), call.arguments.clone(), format!("{} ({})", q.label, q.state)));
        }
        fn fold_usage(&self) {}
        fn take_images(&mut self) -> Vec<Image> {
            vec![]
        }
    }
    // the fake Mac and drive, the 清单 ticking all but 作品: four cases (小柚 under another name, 作品 not ticked, 照片/其它 renamed, 回忆_2606 a copy)
    let dir = crate::db::tests::temp_dir("real-backup-look");
    let j = jn::Janitor::new(jn::Mode::Sandbox, std::path::Path::new("/Users/nobody"), &dir);
    backup::ensure_fake(&j).unwrap();
    let picked = ["资料", "照片", "小柚", "回忆", "回忆_2606", "影音"].map(String::from).to_vec();
    let bs = backup::settled(&j, &backup::Settings { drive: Some(backup::DriveId { uuid: jn::fake::DRIVE_UUID.into(), name: jn::fake::DRIVE.into() }), picked: Some(picked), ..Default::default() });
    backup::compare_all(&j, &bs);
    let p = ja::prompt_with(&j, &Default::default(), &[], ja::builtin_skill(), false, &bs);
    let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
    let q = backup::look::question(jn::fake::DRIVE);
    let request = Request { system: ja::system_of(&p), prompt: q.clone(), rounds: Some(ja::ROUNDS), thinking, ..Request::default() };
    let tools = ja::tools();
    let messages = request.messages_with(0, &q);
    let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
    let mut h = JanitorHost { target, j: j.clone(), bs: bs.clone(), cards: vec![], calls: Default::default(), content: String::new(), reasoning: String::new() };
    let counter = Counter::for_target(&h.target);
    let t = std::time::Instant::now();
    let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used));
    println!("\n==================== 自动看一眼（{:.1}s, {r:?}）", t.elapsed().as_secs_f64());
    for (round, name, args, a) in h.calls.borrow().iter() {
        println!("  [{round}] {name} {} → {a}", args.chars().take(160).collect::<String>());
    }
    println!("--- answer ({} chars reasoning)\n{}", h.reasoning.chars().count(), h.content.trim());
    println!("--- cards");
    let mut done: Vec<String> = Vec::new();
    for c in &h.cards {
        let what = match c.kind.as_str() {
            "task" => c.task.as_ref().map(|t| format!("{} {} → {}（{}）", c.title, t.source, t.target, t.why)).unwrap_or_default(),
            "move" => c.items.iter().map(|i| format!("{}{}（{}）", i.path, i.to.as_ref().map(|t| format!(" → {t}")).unwrap_or_default(), i.why)).collect::<Vec<_>>().join("；"),
            _ => c.title.clone(),
        };
        println!("  {} · {what}", c.kind);
        match c.kind.as_str() {
            "task" => done.extend(c.task.iter().map(|t| format!("task:{}", t.source.rsplit('/').next().unwrap_or_default()))),
            "move" => done.extend(c.items.iter().map(|i| format!("move:{}", i.path))),
            _ => {}
        }
    }
    let want = ["move:回忆/小柚", "move:照片/其它"];
    let hit: Vec<&&str> = want.iter().filter(|w| done.iter().any(|d| d == **w)).collect();
    println!("--- 两张该出的卡片出了 {} 张：{hit:?}；多出来的：{:?}；说到没勾的作品：{}；说到归档的影音：{}", hit.len(), done.iter().filter(|d| !want.contains(&d.as_str())).collect::<Vec<_>>(), h.content.contains("作品"), h.content.contains("影音"));
    assert!(r.is_ok(), "{r:?}");
    assert!(!h.content.to_lowercase().contains("vault") && h.cards.iter().all(|c| !serde_json::to_string(c).unwrap().to_lowercase().contains("vault")));
}

/// A 定时任务 changes a file like a conversation does (2.1.0 P6): written at the reply's end, 撤销 in that conversation;
/// its note says so.
#[test]
fn a_scheduled_task_changes_a_file_itself() {
    if skills::enginekit::carding_for_tests().is_none() {
        return;
    }
    let dir = crate::db::tests::temp_dir("chat-scheduled-file");
    let youzi = memory_db();
    let path = dir.join("周报.md");
    std::fs::write(&path, "# 周报\n\n这周做完了知识库。\n").unwrap();
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.run_id = begin_run(&youzi, None, "每周回顾", "local:x", "X").unwrap().run_id;
    h.editable = vec![skills::toolbox::Editable { name: "周报.md".into(), path: path.display().to_string(), from: "附件".into() }];
    h.place = crate::youzi::fileundo::Place::test(&dir);
    h.youzi = Some(youzi);
    h.files_dir = Some(dir.join("files"));
    h.script = vec![ToolCall { id: "t1".into(), name: "txt_edit".into(), arguments: r#"{"file":"周报.md","edits":[{"old":"知识库。","new":"知识库和搜索。"}]}"#.into() }];
    ask(&mut h, "按周报写本周回顾").unwrap();
    assert!(h.recorded.borrow()[0].3.result.contains("改好了"), "{:?}", h.recorded.borrow()[0].3);
    let youzi = h.youzi.as_ref().unwrap();
    let draft = h.draft.take().unwrap();
    let card = crate::youzi::drafts::land(youzi, &h.place, &draft).unwrap().unwrap();
    assert!(card.state == "written" && card.undoable, "{card:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 周报\n\n这周做完了知识库和搜索。\n");
    let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
    let note = crate::youzi::schedule::note("每周回顾", &rule, "2026-12-10 09:00");
    assert!(note.contains("直接改") && !note.contains("只是提议"), "{note}");
}

/// The merged tools through the generation loop (generate.rs: old names turned into today's, an action this reply
/// doesn't have refused, what an action needs asked for) and run as AppHost runs them: every action of 记忆本 and
/// 定时任务, 书单检索 by kind, 影单检索 when only 书单 is on.
#[test]
fn merged_tools_run_each_action_and_take_old_names() {
    use crate::youzi::{memory, own};
    use serde_json::json;
    let dir = crate::db::tests::temp_dir("chat-merged");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let next: i64 = st.youzi.with_db(|c| c.query_row("SELECT coalesce(max(id), 0) + 1 FROM schedules", [], |r| r.get(0)).map_err(crate::modules::common::err)).unwrap();
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    h.state = Some(st);
    let groups: Vec<String> = memory::START_GROUPS.map(String::from).to_vec();
    let tools = vec![memory::definition(&groups), own::definition(), skills::definition(&[skills::skill(skills::BOOKS).unwrap()]).unwrap()];
    let call = |name: &str, args: serde_json::Value| ToolCall { id: String::new(), name: name.into(), arguments: args.to_string() };
    h.script = vec![
        call("memory_add", json!({ "group": "偏好和口味", "content": "不吃香菜" })),
        call(memory::TOOL, json!({ "action": "add", "group": "偏好和口味", "content": "不吃葱" })),
        call(memory::TOOL, json!({ "action": "edit", "id": 1, "content": "不吃香菜和芹菜" })),
        call(memory::TOOL, json!({ "action": "merge", "ids": [1, 2], "content": "不吃香菜、芹菜和葱" })),
        call(memory::TOOL, json!({ "action": "move", "id": 1, "layer": "archive" })),
        call("memory_find", json!({ "query": "香菜" })),
        call(memory::TOOL, json!({ "action": "delete", "id": 1 })),
        call(memory::TOOL, json!({ "action": "tidy" })),
        call(memory::TOOL, json!({ "action": "move", "id": 1 })),
        call("pomelo_schedule_add", json!({ "name": "喝水", "every": "day", "at": "08:00", "prompt": "提醒我喝水" })),
        call(own::SCHEDULE, json!({ "action": "list" })),
        call(own::SCHEDULE, json!({ "action": "edit", "id": next, "enabled": false })),
        call("pomelo_schedule_delete", json!({ "id": next })),
        call(own::SCHEDULE, json!({ "action": "add", "name": "周报", "every": "week", "at": "20:00", "prompt": "提醒我" })),
        call("pomelo_find_book", json!({ "titles": ["三体"] })),
        call(skills::WORKS_TOOL, json!({ "kind": "film", "titles": ["霸王别姬"] })),
    ];
    let request = Request { prompt: "好".into(), ..Request::default() };
    let messages = request.messages_with(0, "好");
    let used: i64 = messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum();
    let counter = Counter::for_target(&h.target);
    let window = 400_000;
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, window, used)).unwrap();
    let got: Vec<(String, String, String)> = h.recorded.borrow().iter().map(|(_, _, c, q)| (c.name.clone(), q.label.clone(), q.state.clone())).collect();
    let want = [
        (memory::TOOL, "记下了：不吃香菜", "done"),
        (memory::TOOL, "记下了：不吃葱", "done"),
        (memory::TOOL, "改了：不吃香菜和芹菜", "done"),
        (memory::TOOL, "合并成：不吃香菜、芹菜和葱", "done"),
        (memory::TOOL, "挪到档案：不吃香菜、芹菜和葱", "done"),
        (memory::TOOL, "找档案（1 条）", "ok"),
        (memory::TOOL, "忘掉了：不吃香菜、芹菜和葱", "done"),
        (memory::TOOL, "开始整理记忆本", "ok"),
        (memory::TOOL, "缺信息", "missing"),
        (own::SCHEDULE, "新建定时任务「喝水」· 每天 08:00", "done"),
        (own::SCHEDULE, "定时任务", "ok"),
        (own::SCHEDULE, "关掉定时任务「喝水」", "done"),
        (own::SCHEDULE, "删除定时任务「喝水」", "done"),
        (own::SCHEDULE, "缺信息", "missing"),
        (skills::WORKS_TOOL, "书单检索「三体」 · 查到 1 个", "ok"),
        (skills::WORKS_TOOL, "这次没有", "failed"),
    ];
    assert_eq!(got.len(), want.len(), "{got:?}");
    for ((name, label, state), (wn, wl, ws)) in got.iter().zip(want) {
        assert_eq!((name.as_str(), label.as_str(), state.as_str()), (wn, wl, ws), "{got:?}");
    }
    // what the model was told: an old name's call ran as today's; the missing day of a week asked for; film is off
    let told: Vec<String> = h.requests[1].0.iter().filter(|m| m.role == "tool").map(|m| m.content.clone()).collect();
    assert!(told[8].starts_with("缺：常驻还是档案\n") && told[13].starts_with("缺：哪天\n") && told[15].contains("kind 这次只能是 book"), "{told:?}");
    // the assistant message carries today's names (the next round's tools match them)
    assert!(h.requests[1].0.iter().flat_map(|m| &m.tool_calls).all(|c| [memory::TOOL, own::SCHEDULE, skills::WORKS_TOOL].contains(&c.name.as_str())));
}

/// A conversation whose earlier replies used the tools' old names goes on: the history carries no tool calls (only what
/// was found, by its label), the next question is answered with today's tools, the export shows the old lines as saved.
#[test]
fn a_history_with_old_tool_names_goes_on() {
    let p = crate::youzi::store::tests::memory_db();
    let b = begin_run(&p, None, "记住我不吃香菜", "local:x", "X").unwrap();
    for (i, (name, label, state)) in [("memory_add", "记下了：不吃香菜", "done"), ("talk_recall", "翻旧对话「香菜」· 1 段", "ok"), ("pomelo_find_book", "书单检索「三体」· 查到 1 个", "ok")].into_iter().enumerate() {
        let call = ToolCall { id: format!("c{i}"), name: name.into(), arguments: "{}".into() };
        data::save_query(&p, b.run_id, i, 1, &call, &Query { module: None, label: label.into(), state: state.into(), result: format!("{label} 的结果"), records: vec![] }).unwrap();
    }
    finish(&p, b.run_id, b.reply_id, &Outcome { content: "记下了。".into(), state: "completed", ..Default::default() }).unwrap();
    let mut request = begin_run(&p, Some(b.session_id), "我不吃什么", "local:x", "X").unwrap().request;
    request.with_lookups(|_| true);
    assert!(request.history.iter().all(|m| m.tool_calls.is_empty()));
    let md = crate::youzi::export::markdown(&p, b.session_id).unwrap();
    assert!(md.contains("记下了：不吃香菜") && md.contains("翻旧对话「香菜」· 1 段"), "{md}");
    let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
    let groups: Vec<String> = crate::youzi::memory::START_GROUPS.map(String::from).to_vec();
    let tools = vec![crate::youzi::memory::definition(&groups), crate::youzi::recall::tool()];
    h.script = vec![ToolCall { id: String::new(), name: "talk_recall".into(), arguments: r#"{"query":"香菜"}"#.into() }];
    let messages = request.messages_with(0, &request.prompt);
    let used: i64 = messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum();
    let counter = Counter::for_target(&h.target);
    let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &counter, &request, messages, 200_000, used));
    assert!(r.is_ok(), "{r:?}");
    // the old name the model wrote ran as pomelo_recall (here: the test host has no recall, so it says so as itself)
    assert_eq!(h.recorded.borrow()[0].2.name, crate::youzi::recall::TOOL);
    assert!(!h.content.is_empty());
}

/// Scripted multi-round host for testing `answer_with_lookups`'s on-demand loading loop.
struct LoadScriptHost {
    rounds: std::collections::VecDeque<Vec<ToolCall>>,
    offered_names: Vec<Vec<String>>,
    offered_dirs: Vec<String>,
    no_calls: Vec<bool>,
    seen_messages: Vec<Vec<Msg>>,
    executed: Vec<(String, String)>,
    recorded: std::cell::RefCell<Vec<(usize, usize, ToolCall, Query)>>,
    can_ask_history: Vec<bool>,
    deck: (Vec<serde_json::Value>, bool),
}

impl LoadScriptHost {
    fn new(rounds: Vec<Vec<ToolCall>>) -> Self {
        Self { rounds: rounds.into(), offered_names: vec![], offered_dirs: vec![], no_calls: vec![], seen_messages: vec![], executed: vec![], recorded: Default::default(), can_ask_history: vec![], deck: (vec![], false) }
    }
}

impl Host for LoadScriptHost {
    fn deck_tools(&self) -> (Vec<serde_json::Value>, bool) {
        self.deck.clone()
    }
    fn set_can_ask(&mut self, can_ask: bool) {
        self.can_ask_history.push(can_ask);
    }
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
        self.offered_names.push(opts.tools.iter().map(tools::load::name).map(String::from).collect());
        self.offered_dirs.push(opts.tools.iter().find(|t| tools::load::name(t) == tools::load::TOOL).and_then(|t| t["function"]["description"].as_str()).unwrap_or("").to_string());
        self.no_calls.push(opts.no_calls);
        self.seen_messages.push(messages);
        if opts.no_calls {
            return (Ok(()), Round { content: "直接回答".into(), ..Default::default() });
        }
        match self.rounds.pop_front() {
            Some(calls) => (Ok(()), Round { calls, ..Default::default() }),
            None => (Ok(()), Round { content: "完成".into(), ..Default::default() }),
        }
    }
    async fn lookup(&mut self, call: &ToolCall, _budget: i64) -> data::Answer {
        self.executed.push((call.name.clone(), call.arguments.clone()));
        data::Answer { module: None, label: format!("执行 {}", call.name), state: "ok", text: format!("结果：{}", call.name), records: vec![] }
    }
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
        self.recorded.borrow_mut().push((position, round, call.clone(), q));
    }
    fn fold_usage(&self) {}
    fn take_images(&mut self) -> Vec<Image> {
        vec![]
    }
}

fn call(name: &str, args: serde_json::Value) -> ToolCall {
    ToolCall { id: String::new(), name: name.into(), arguments: args.to_string() }
}

fn sample_plan(scene: tools::Scene, s: &tools::Situation, hidden: &[&str]) -> tools::Plan {
    let p = crate::db::tests::memory_db();
    data::tests::seed_finance(&p);
    let y = crate::youzi::store::tests::memory_db();
    let keys = crate::youzi::cloud::KeyStore::memory();
    let env = skills::Env { mode: crate::youzi::Mode::Mock, keys: &keys };
    let allowed: Vec<String> = data::MODULES.iter().map(|m| m.key.to_string()).chain([data::FIN_FLOW.to_string(), data::SEEKER.to_string()]).collect();
    let acc = data::Access { hidden: hidden.iter().map(|x| x.to_string()).collect(), cloud: true, cloud_allowed: allowed, made: vec![] };
    tools::offer(&y, env, &acc, scene, s).unwrap()
}

/// On-demand loading: load, idempotence, append order, invalid/partial names, implicit read/write (no card),
/// same-batch parallel isolation, next-round definitions, window rejection, and consecutive empty-load cap.
#[test]
fn on_demand_loading_semantics() {
    use serde_json::json;
    use tools::load;
    let counter = Counter;
    let req = Request { prompt: "测试".into(), ..Default::default() };

    // 1. Partial success, invalid name suggestion, append order, idempotence, stable directory
    let plan = sample_plan(tools::Scene::Chat, &tools::Situation::default(), &[]);
    let base_len = plan.tools.len();
    let mut h = LoadScriptHost::new(vec![
        vec![call(load::TOOL, json!({ "names": ["pomelo_qbank", "pomelo_schedul", "pomelo_schedule", "pomelo_qbank"] }))],
        vec![call(load::TOOL, json!({ "names": ["pomelo_qbank"] }))],
        vec![call("pomelo_schedule", json!({ "action": "list" }))],
    ]);
    let msgs = req.messages_with(0, "测试");
    let used = context::PROMPT_OVERHEAD + msgs.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    // Round 1 sees qbank then schedule appended; Round 2 idempotent (no duplicate); directory never shrinks
    assert_eq!(&h.offered_names[1][base_len..], ["pomelo_qbank", "pomelo_schedule"]);
    assert_eq!(h.offered_names[2], h.offered_names[1]);
    assert_eq!(h.offered_dirs[0], h.offered_dirs[1]);
    assert_eq!(h.offered_dirs[1], h.offered_dirs[2]);
    let first_tool_reply = &h.seen_messages[1].iter().find(|m| m.role == "tool").unwrap().content;
    assert!(first_tool_reply.contains("已加载：pomelo_qbank、pomelo_schedule") && first_tool_reply.contains("没有 pomelo_schedul") && first_tool_reply.contains("相近："), "{first_tool_reply}");
    assert_eq!(h.executed.len(), 1);
    assert_eq!(h.executed[0].0, "pomelo_schedule");

    // 2. Same-batch parallel: loading in batch doesn't allow calling that tool in the same batch; batch appends in model order
    let mut h = LoadScriptHost::new(vec![
        vec![call(load::TOOL, json!({ "names": ["pomelo_schedule"] })), call("pomelo_schedule", json!({ "action": "list" }))],
        vec![call("pomelo_schedule", json!({ "action": "list" }))],
    ]);
    let msgs = req.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    // Executed only once (round 1, NOT round 0)
    assert_eq!(h.executed.len(), 1);
    let r0_tools: Vec<&str> = h.seen_messages[1].iter().filter(|m| m.role == "tool").map(|m| m.content.as_str()).collect();
    assert_eq!(r0_tools, ["已加载：pomelo_schedule", "这个工具刚加载，照它的参数重新调用。"]);
    assert_eq!(&h.offered_names[1][base_len..], ["pomelo_schedule"]);

    // 3. Direct call to unloaded read & write tools (TEMP): neither executes (write produces NO card), both loaded for next round
    let temp = sample_plan(tools::Scene::Chat, &tools::Situation { temp: true, page: Some("todo".into()), ..Default::default() }, &[]);
    let temp_base = temp.tools.len();
    let mut h = LoadScriptHost::new(vec![
        vec![call("pomelo_finance", json!({ "view": "entries" })), call("pomelo_write_entry", json!({ "action": "add", "amount": 35, "note": "午饭" }))],
        vec![call("pomelo_write_entry", json!({ "action": "add", "amount": 35, "note": "午饭" }))],
    ]);
    let msgs = req.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &temp.tools, &temp.deferred, &temp.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    assert_eq!(h.executed.len(), 1); // only round 1 executed; round 0 neither read nor write ran
    assert_eq!(&h.offered_names[1][temp_base..], ["pomelo_finance", "pomelo_write_entry"]);
    let r0_replies: Vec<&str> = h.seen_messages[1].iter().filter(|m| m.role == "tool").map(|m| m.content.as_str()).collect();
    assert_eq!(r0_replies, ["这个工具刚加载，照它的参数重新调用。", "这个工具刚加载，照它的参数重新调用。"]);

    // 4. Rejects load when tool does not fit the remaining window
    let pdf_plan = sample_plan(tools::Scene::Chat, &tools::Situation { ctx: skills::Ctx { files: true, pdf: true, ..Default::default() }, attachment_engines: vec!["pdf".into()], ..Default::default() }, &[]);
    let pcost = context::estimate(&serde_json::to_string(&pdf_plan.tools).unwrap()) + TOOLS_OVERHEAD;
    let tight_window = ((used + pcost + MIN_ROOM + 200) * 4) / 3; // fits current tools, NOT pdf_edit (~1700 tokens)
    let mut h = LoadScriptHost::new(vec![vec![call(load::TOOL, json!({ "names": ["pdf_edit"] }))]]);
    let msgs = req.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &pdf_plan.tools, &pdf_plan.deferred, &pdf_plan.preloaded, &counter, &req, msgs, tight_window, used)).unwrap();
    assert!(!h.offered_names.last().unwrap().iter().any(|n| n == "pdf_edit"));
    let reply = &h.seen_messages[1].iter().find(|m| m.role == "tool").unwrap().content;
    assert!(reply.contains("放不下"), "{reply}");
    assert!(h.recorded.borrow().iter().any(|(_, _, _, q)| q.state == "failed" && q.result.contains("放不下")));

    // 5. Consecutive empty-load cap (3 consecutive loading-only rounds stops and forces an answer)
    let mut h = LoadScriptHost::new(vec![
        vec![call(load::TOOL, json!({ "names": ["pomelo_schedule"] }))],
        vec![call(load::TOOL, json!({ "names": ["pomelo_qbank"] }))],
        vec![call(load::TOOL, json!({ "names": ["pomelo_side_open"] }))],
        vec![call("pomelo_schedule", json!({ "action": "list" }))], // should never be reached
    ]);
    let msgs = req.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    assert_eq!(h.executed.len(), 0);
    assert_eq!(h.no_calls.last(), Some(&true));
    assert!(h.seen_messages.last().unwrap().iter().any(|m| m.role == "user" && m.content.contains("不再加载工具")));

    // 6. Loading round doesn't consume lookup rounds (with rounds = 1, load + call both succeed)
    let one_round = Request { prompt: "测试".into(), rounds: Some(1), ..Default::default() };
    let mut h = LoadScriptHost::new(vec![
        vec![call(load::TOOL, json!({ "names": ["pomelo_schedule"] }))],
        vec![call("pomelo_schedule", json!({ "action": "list" }))],
    ]);
    let msgs = one_round.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &plan.tools, &plan.deferred, &plan.preloaded, &counter, &one_round, msgs, 200_000, used)).unwrap();
    assert_eq!(h.executed.len(), 1);
    assert_eq!(h.executed[0].0, "pomelo_schedule");
}

/// A deck made in the reply can be changed in it: its tools join the directory, or (复盘记录, which has none) the next round.
#[test]
fn a_deck_just_made_brings_its_tools() {
    use serde_json::json;
    use tools::load;
    let req = Request { prompt: "测试".into(), ..Default::default() };
    for (scene, on_demand) in [(tools::Scene::Chat, true), (tools::Scene::Record, false)] {
        let plain = sample_plan(scene, &tools::Situation::default(), &[]);
        let with_deck = sample_plan(scene, &tools::Situation { ctx: skills::Ctx { slides: true, ..Default::default() }, ..Default::default() }, &[]);
        assert_eq!(with_deck.tools.iter().any(|d| load::name(d) == load::TOOL), on_demand);
        let mut rounds = vec![vec![call("ppt_create", json!({ "name": "x" }))]];
        if on_demand {
            rounds.push(vec![call(load::TOOL, json!({ "names": ["ppt_edit"] }))]);
        }
        rounds.push(vec![call("ppt_edit", json!({ "file": "x.pptx" }))]);
        let mut h = LoadScriptHost::new(rounds);
        h.deck = (if on_demand { with_deck.deferred } else { with_deck.tools }.into_iter().filter(|d| load::name(d) == "ppt_edit").collect(), on_demand);
        // (in the chat ppt_create itself is on demand)
        let given: Vec<_> = plain.tools.iter().chain(plain.deferred.iter().filter(|d| load::name(d) == "ppt_create")).cloned().collect();
        let msgs = req.messages_with(0, "测试");
        tauri::async_runtime::block_on(answer_with_lookups(&mut h, &given, &plain.deferred, &Default::default(), &Counter, &req, msgs, 200_000, 1000)).unwrap();
        assert_eq!(h.executed.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["ppt_create", "ppt_edit"], "{scene:?}");
    }
}

/// Restoring loaded tools: preserves set & order on reopen, respects branches on regenerate/switch,
/// unloads records dropped out of the retention window by tidy, and keeps silent preloads hidden from lookups_of.
#[test]
fn on_demand_restore_branch_and_tidy() {
    use tools::load;
    let c = crate::youzi::store::tests::memory_db();
    let b1 = begin_run(&c, None, "第一问", "cloud:x", "X").unwrap();
    // Save a silent preload + two explicit loads in order: qbank, then schedule
    let preload = load::Loaded { names: vec!["pomelo_todo".into()], attachments: vec![], files: false };
    data::save_query(&c, b1.run_id, 0, 0, &ToolCall { id: load::PRELOAD_CALL.into(), name: load::TOOL.into(), arguments: serde_json::to_string(&preload).unwrap() }, &Query { module: None, label: "加载工具 · 1 件".into(), state: load::STATE.into(), result: String::new(), records: vec![] }).unwrap();
    let l1 = load::Loaded { names: vec!["pomelo_qbank".into()], ..Default::default() };
    data::save_query(&c, b1.run_id, 1, 1, &ToolCall { id: "c1".into(), name: load::TOOL.into(), arguments: serde_json::to_string(&l1).unwrap() }, &Query { module: None, label: "加载工具 · 1 件".into(), state: load::STATE.into(), result: "已加载：pomelo_qbank".into(), records: vec![] }).unwrap();
    let l2 = load::Loaded { names: vec!["pomelo_schedule".into()], ..Default::default() };
    data::save_query(&c, b1.run_id, 2, 2, &ToolCall { id: "c2".into(), name: load::TOOL.into(), arguments: serde_json::to_string(&l2).unwrap() }, &Query { module: None, label: "加载工具 · 1 件".into(), state: load::STATE.into(), result: "已加载：pomelo_schedule".into(), records: vec![] }).unwrap();
    finish(&c, b1.run_id, b1.reply_id, &Outcome { content: "分支一回复".into(), state: "completed", ..Default::default() }).unwrap();

    // Silent preload is hidden from UI lookups_of, while model loads are shown
    let shown_q = data::lookups_of(&c, b1.run_id).unwrap();
    assert_eq!(shown_q.len(), 2);
    assert!(shown_q.iter().all(|q| q.label == "加载工具 · 1 件"));

    // Reopen / next turn restores exact order (preload + explicit)
    let b2 = begin_run(&c, Some(b1.session_id), "第二问", "cloud:x", "X").unwrap();
    let restored = load::restored(b2.request.loads.iter().map(|(_, r)| r.clone()));
    assert_eq!(restored.names, ["pomelo_todo", "pomelo_qbank", "pomelo_schedule"]);
    finish(&c, b2.run_id, b2.reply_id, &Outcome { content: "第二问回复".into(), state: "completed", ..Default::default() }).unwrap();

    // Regenerate reply 1 into Branch B loading only pomelo_side_open
    let b1_v2 = begin_version(&c, b1.reply_id, None, "cloud:x", "X", &[]).unwrap();
    let lb = load::Loaded { names: vec!["pomelo_side_open".into()], ..Default::default() };
    data::save_query(&c, b1_v2.run_id, 0, 1, &ToolCall { id: "cb".into(), name: load::TOOL.into(), arguments: serde_json::to_string(&lb).unwrap() }, &Query { module: None, label: "加载工具 · 1 件".into(), state: load::STATE.into(), result: "已加载：pomelo_side_open".into(), records: vec![] }).unwrap();
    finish(&c, b1_v2.run_id, b1_v2.reply_id, &Outcome { content: "分支二回复".into(), state: "completed", ..Default::default() }).unwrap();

    // On Branch B: only pomelo_side_open is restored
    let on_b = begin_run(&c, Some(b1.session_id), "分支二追问", "cloud:x", "X").unwrap();
    assert_eq!(load::restored(on_b.request.loads.iter().map(|(_, r)| r.clone())).names, ["pomelo_side_open"]);
    finish(&c, on_b.run_id, on_b.reply_id, &Outcome { content: "好".into(), state: "completed", ..Default::default() }).unwrap();

    // Switch back to Branch A: only Branch A's loads are restored
    switch_version(&c, b1_v2.reply_id, -1).unwrap();
    let back_a = begin_run(&c, Some(b1.session_id), "回到分支一", "cloud:x", "X").unwrap();
    assert_eq!(load::restored(back_a.request.loads.iter().map(|(_, r)| r.clone())).names, ["pomelo_todo", "pomelo_qbank", "pomelo_schedule"]);

    // Tidied window: loads before `from` drop out and unload
    let (_, turns) = context::turns_from(&c, b1.session_id, b1.user_id).unwrap();
    let after_tidy = context::request_at(&c, b1.session_id, &turns, "整理后", Some(b2.user_id)).unwrap();
    assert!(load::restored(after_tidy.loads.iter().map(|(_, r)| r.clone())).names.is_empty());
}

/// Permissions, TEMP page switching, KB vs attachment preloading, asked skill persistence, and mock load-then-call.
#[test]
fn on_demand_permissions_temp_and_pdf_flow() {
    use serde_json::json;
    use tools::load;
    let counter = Counter;
    let req = Request { prompt: "测试".into(), ..Default::default() };

    // 1. Hidden module tools absent from directory and cannot be loaded
    let temp_hidden = sample_plan(tools::Scene::Chat, &tools::Situation { temp: true, page: Some("todo".into()), ..Default::default() }, &["finance"]);
    assert!(!temp_hidden.deferred.iter().any(|d| matches!(load::name(d), "pomelo_finance" | "pomelo_write_entry")));
    let mut h = LoadScriptHost::new(vec![vec![call(load::TOOL, json!({ "names": ["pomelo_finance"] }))]]);
    let msgs = req.messages_with(0, "测试");
    let used = context::PROMPT_OVERHEAD + msgs.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &temp_hidden.tools, &temp_hidden.deferred, &temp_hidden.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    assert!(!h.offered_names.last().unwrap().iter().any(|n| n == "pomelo_finance"));
    assert!(h.seen_messages[1].iter().any(|m| m.role == "tool" && m.content.contains("没有 pomelo_finance")));

    // 2. Worker cannot load write tools
    let worker = sample_plan(tools::Scene::Worker, &tools::Situation { ctx: skills::Ctx { files: true, pdf: true, ..Default::default() }, attachment_engines: vec!["pdf".into()], unattended: true, ..Default::default() }, &[]);
    assert!(!worker.deferred.iter().any(|d| load::name(d) == "pdf_edit" || load::name(d) == "pomelo_write_task"));
    let mut h = LoadScriptHost::new(vec![vec![call(load::TOOL, json!({ "names": ["pdf_edit"] }))]]);
    let msgs = req.messages_with(0, "测试");
    tauri::async_runtime::block_on(answer_with_lookups(&mut h, &worker.tools, &worker.deferred, &worker.preloaded, &counter, &req, msgs, 200_000, used)).unwrap();
    assert!(!h.offered_names.last().unwrap().iter().any(|n| n == "pdf_edit"));

    // 3. TEMP switching page keeps previous preloaded module tools and appends new ones
    let t1 = sample_plan(tools::Scene::Chat, &tools::Situation { temp: true, page: Some("todo".into()), ..Default::default() }, &[]);
    assert!(t1.tools.iter().any(|d| load::name(d) == "pomelo_todo") && t1.tools.iter().any(|d| load::name(d) == "pomelo_write_task"));
    let t2 = sample_plan(tools::Scene::Chat, &tools::Situation { temp: true, page: Some("finance".into()), loaded: t1.preloaded.clone(), ..Default::default() }, &[]);
    let t2_names: Vec<&str> = t2.tools.iter().map(load::name).collect();
    assert!(["pomelo_todo", "pomelo_write_task", "pomelo_finance", "pomelo_write_entry", "pomelo_set_balance"].iter().all(|n| t2_names.contains(n)), "{t2_names:?}");
    assert_eq!(t2.preloaded.names, ["pomelo_finance", "pomelo_write_entry", "pomelo_set_balance"]);

    // 4. KB alone does NOT preload engine toolboxes; 联网搜索 is there without asking
    let kb_only = sample_plan(tools::Scene::Chat, &tools::Situation { ctx: skills::Ctx { kb: true, pdf: true, tables: true, docs: true, text: true, ..Default::default() }, ..Default::default() }, &[]);
    assert!(!kb_only.tools.iter().any(|d| load::name(d) == "pdf_read" || load::name(d) == "word_read" || load::name(d) == "excel_read"));
    assert!(kb_only.deferred.iter().any(|d| load::name(d) == "pdf_read"));
    assert!(kb_only.tools.iter().chain(&kb_only.deferred).any(|d| load::name(d) == skills::web::TOOL));

    // 5. PDF attachment: 3 reads preloaded, pdf_edit deferred; mock model loads pdf_edit first then calls it; fileundo gates unchanged
    let pdf_plan = sample_plan(tools::Scene::Chat, &tools::Situation { ctx: skills::Ctx { files: true, pdf: true, ..Default::default() }, attachment_engines: vec!["pdf".into()], ..Default::default() }, &[]);
    let pnames: Vec<&str> = pdf_plan.tools.iter().map(load::name).collect();
    assert!(["pdf_read", "pdf_find", "pdf_outline"].iter().all(|n| pnames.contains(n)));
    assert!(!pnames.contains(&"pdf_edit") && pdf_plan.deferred.iter().any(|d| load::name(d) == "pdf_edit"));
    assert!(skills::enginekit::known().always_asks("pdf_redact"));
    let mut mock_host = TestHost::new(made_up_db(), data::Access::default());
    let q = "把 合同.pdf 的标题改成 新合同";
    let mreq = Request { data: format!("今天是 {}", data::tests::TODAY), prompt: q.into(), ..Default::default() };
    let mmsgs = mreq.messages_with(0, q);
    let mused = context::PROMPT_OVERHEAD + mmsgs.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
    tauri::async_runtime::block_on(answer_with_lookups(&mut mock_host, &pdf_plan.tools, &pdf_plan.deferred, &pdf_plan.preloaded, &counter, &mreq, mmsgs, 200_000, mused)).unwrap();
    let rec: Vec<String> = mock_host.recorded.borrow().iter().filter(|(_, _, c, _)| c.id != load::PRELOAD_CALL).map(|(_, _, c, _)| c.name.clone()).collect();
    assert_eq!(rec, [load::TOOL, "pdf_edit"]);
}
