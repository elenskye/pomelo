use super::card::{cancel, confirm, Pick};
use super::ops::Written;
use super::*;
use crate::modules::common::add_days;
use crate::modules::{articles, books, drawing, jobs, notes, packing, todo};
use rusqlite::Connection;

fn seeded() -> Connection {
    let c = crate::db::tests::memory_db();
    c.execute_batch(
        "INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1), ('学业', 2);
         INSERT INTO fin_entries (flow, amount, currency, day) VALUES ('out', 100, 'CNY', date('now', 'localtime'));",
    )
    .unwrap();
    c
}

fn patch_of(p: &Proposal) -> &Value {
    match &p.choices[0].op {
        Op::AddEntry { patch } | Op::AddTask { patch } | Op::AddJob { patch } | Op::AddNote { patch } | Op::AddWork { patch, .. } | Op::AddTrip { patch, .. } => patch,
        Op::EditEntry { patch, .. } | Op::EditJob { patch, .. } | Op::EditWork { patch, .. } | Op::EditLesson { patch, .. } | Op::EditNote { patch, .. } => patch,
        other => panic!("no patch: {other:?}"),
    }
}

fn count(c: &Connection, table: &str) -> i64 {
    c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

/// Proposes and writes the (only) choice like confirming would.
fn write(c: &Connection, tool: &str, args: &str, question: &str) -> (Proposal, Written) {
    let today = todo::today(c).unwrap();
    let p = propose(c, tool, args, question, &today).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
    assert_eq!(p.choices.len(), 1, "{tool}: {:?}", p.choices.iter().map(|c| &c.title).collect::<Vec<_>>());
    let w = ops::apply(c, &p.choices[0].op, &today).unwrap();
    (p, w)
}

fn field<'a>(p: &'a Proposal, label: &str) -> &'a Field {
    p.choices[0].fields.iter().find(|f| f.label == label).unwrap_or_else(|| panic!("no {label}: {:?}", p.choices[0].fields))
}

#[test]
fn a_proposal_is_checked_but_never_written() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let p = propose(&c, ADD_ENTRY, r#"{"amount": 35, "note": "午饭", "kind": "餐饮"}"#, "午饭 35", &today).unwrap();
    assert_eq!(patch_of(&p)["amount"], 3500);
    assert_eq!((patch_of(&p)["currency"].as_str(), patch_of(&p)["day"].as_str()), (Some("CNY"), Some(today.as_str()))); // usual currency, today
    assert!(p.choices[0].title.contains("午饭 ¥35"), "{}", p.choices[0].title);
    assert_eq!(p.label, "记一笔收支");
    assert_eq!(count(&c, "fin_entries"), 1); // the trial left nothing
    // the module's own rules refuse what it would refuse
    assert!(propose(&c, ADD_ENTRY, r#"{"note": "午饭"}"#, "午饭", &today).unwrap_err().contains("金额"));
    assert!(propose(&c, ADD_ENTRY, r#"{"amount": -5}"#, "x", &today).is_err());
    // a date word in the question wins over the model's arithmetic
    let y = add_days(&today, -1);
    let p = propose(&c, ADD_ENTRY, r#"{"amount": 20, "day": "2020-01-01"}"#, "昨天打车 20", &today).unwrap();
    assert_eq!(patch_of(&p)["day"].as_str(), Some(y.as_str()));
    // …but not where the model said today (「午饭 35，昨天打车 20」: the 午饭 is today's)
    let p = propose(&c, ADD_ENTRY, &format!(r#"{{"amount": 35, "day": "{today}"}}"#), "午饭 35，昨天打车 20", &today).unwrap();
    assert_eq!(patch_of(&p)["day"].as_str(), Some(today.as_str()));
    assert!(answer(ADD_ENTRY, Ok(("1-1", 1, &p)), false).text.contains("（收支 支出；金额 ¥35；"), "{}", answer(ADD_ENTRY, Ok(("1-1", 1, &p)), false).text);

    let t = propose(&c, ADD_TASK, r#"{"title": "交房租", "due_date": "2020-01-01"}"#, "提醒我明天交房租", &today).unwrap();
    assert_eq!(field(&t, "在").after, "生活"); // no group named: the first
    assert_eq!(field(&t, "时间").after, format!("截止 {}", add_days(&today, 1).replace('-', "/")));
    let t = propose(&c, ADD_TASK, r#"{"title": "复习", "group": "学业"}"#, "学业里加个复习", &today).unwrap();
    assert!(t.choices[0].fields.iter().any(|f| f.label == "在" && f.after == "学业"));
    assert_eq!(count(&c, "todo_tasks"), 0);
    assert!(propose(&c, ADD_TASK, r#"{"due_date": "2026-10-20"}"#, "x", &today).is_err());
}

/// Values the model got wrong are left out or put right, not written as they are.
#[test]
fn added_values_are_checked() {
    let c = seeded();
    let today = "2026-10-12";
    let entry = |args: &str| propose(&c, ADD_ENTRY, args, "", today).map(|p| patch_of(&p).clone());
    assert!(entry(r#"{"amount": 12, "kind":"不存在"}"#).unwrap_err().contains("分类"));
    assert!(entry(r#"{"amount": 12, "day":"2026-02-30"}"#).unwrap_err().contains("day"));
    let e = entry(r#"{"amount": "¥12.5", "currency": "港币", "flow": "支出"}"#).unwrap();
    assert_eq!((e["amount"].as_i64(), e["currency"].as_str(), e["day"].as_str(), e.get("kindId")), (Some(1250), Some("HKD"), Some(today), None));
    assert_eq!(entry(r#"{"amount": 9, "kind": "津贴"}"#).unwrap()["flow"], "in"); // an income 分类 means income
    let said = |tool: &str, args: &str| propose(&c, tool, args, "", today).unwrap();
    let line = |p: &Proposal, l: &str| p.choices[0].fields.iter().find(|f| f.label == l).map(|f| f.after.clone());
    let work = |args: &str| said(ADD_WORK, args);
    let w = work(r#"{"kind": "book", "title": "《沙丘》", "rating": 9, "year": "公元前", "status": "想读"}"#);
    assert_eq!((line(&w, "名称"), line(&w, "状态"), line(&w, "星级"), line(&w, "读完")), (Some("沙丘".into()), Some("想读".into()), None, None));
    assert!(w.note.as_deref().is_some_and(|n| n.contains("rating 9") && n.contains("year 公元前")), "{:?}", w.note); // left out, and said
    let year = todo::today(&c).unwrap()[..4].to_string();
    assert_eq!(line(&work(r#"{"kind": "film", "title": "沙丘", "status": "看完", "rating": 4}"#), "看完"), Some(format!("{year} 年"))); // finished, no year: this one
    assert_eq!(line(&work(r#"{"kind": "film", "title": "沙丘", "status": "todo", "year": "2026"}"#), "看完"), None); // a year only once finished
    let task = |args: &str| line(&said(ADD_TASK, args), "时间");
    assert!(propose(&c, ADD_TASK, r#"{"title": "x", "start_date": "2026-11-01", "due_date": "2026-10-20"}"#, "", today).unwrap_err().contains("不能晚于")); // said, not dropped
    assert_eq!(task(r#"{"title": "x", "start_date": "2026-10-13"}"#).as_deref(), Some("截止 2026/10/13")); // one day: the day it's due
}

#[test]
fn cards_keep_their_items_and_the_rules_refuse() {
    let p = crate::youzi::store::tests::memory_db();
    p.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").unwrap();
    let choice = |t: &str| Choice { title: t.into(), fields: vec![Field { label: "金额".into(), before: None, after: "¥35".into(), long: false }], op: Op::AddEntry { patch: json!({"amount": 3500}) } };
    let prop = Proposal { tool: ADD_ENTRY.into(), module: "finance".into(), label: "记一笔收支".into(), choices: vec![choice("午饭 ¥35")], more: 0, note: None };
    assert_eq!(add(&p, 1, &prop).unwrap(), 1);
    let two = Proposal { tool: EDIT_ENTRY.into(), choices: vec![choice("10/13 午饭 ¥35"), choice("10/14 午饭 ¥30")], ..prop.clone() };
    assert_eq!(add(&p, 1, &two).unwrap(), 2);
    let card = card_of(&p, 1).unwrap().unwrap();
    assert_eq!((card.state.as_str(), card.items.len(), card.items[1].checked), ("pending", 2, true));
    assert_eq!(card.items[1].options.as_ref().map(|o| o.len()), Some(2));
    assert_eq!((card.items[1].title.as_str(), card.items[1].label.as_str()), ("2 条待选", "改一笔收支"));
    assert_eq!(cancel(&p, 1).unwrap().state, "cancelled");
    assert!(cancel(&p, 1).is_err());
    assert!(card_of(&p, 9).unwrap().is_none());

    let cloud = Access { cloud: true, cloud_allowed: vec!["todo".into(), "books".into()], ..Access::default() };
    let r = refused(&cloud, EDIT_ENTRY, "{}").unwrap();
    assert!(r.state == "blocked" && r.text.contains("「钱来钱往 · 收支不发给云端，这次不能记」"));
    // 钱来钱往 by part: 收支 may go, 资产 not → 记一笔 yes, 更新余额 no
    let flow = Access { cloud: true, cloud_allowed: vec![crate::youzi::data::FIN_FLOW.into()], ..Access::default() };
    assert!(refused(&flow, ADD_ENTRY, "{}").is_none());
    assert!(refused(&flow, SET_BALANCE, "{}").unwrap().text.contains("「钱来钱往 · 资产不发给云端，这次不能记」"));
    assert!(refused(&cloud, WRITE_TASK, "{}").is_none());
    assert!(refused(&cloud, WRITE_WORK, r#"{"kind": "book"}"#).is_none());
    assert!(refused(&cloud, WRITE_WORK, r#"{"kind": "film"}"#).is_some()); // not allowed in this setting
    assert!(refused(&Access { hidden: vec!["todo".into()], ..Access::default() }, WRITE_TASK, "{}").is_some());
    let names = |a: &Access| tools(a).iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let visible = names(&Access::default());
    assert!(visible.iter().any(|n| n == days::TOOL) && !visible.iter().any(|n| n == made::TOOL));
    let no_finance = names(&Access { hidden: vec!["finance".into()], ..Access::default() });
    assert_eq!(no_finance.len(), visible.len() - 2);
    assert!(!no_finance.iter().any(|n| n == "pomelo_write_entry" || n == SET_BALANCE));
    let no_books = tools(&Access { hidden: vec!["books".into()], ..Access::default() });
    let work = no_books.iter().find(|t| t["function"]["name"] == "pomelo_write_work").unwrap();
    assert_eq!(work["function"]["parameters"]["properties"]["kind"]["enum"], json!(["film", "game"]));
    let pomelo = seeded();
    let text = instructions(&pomelo, &cloud, "2026-10-14").unwrap();
    assert!(text.contains("记待办") && !text.contains("记一笔收支") && text.contains("摸鱼读读：类型") && !text.contains("钱来钱往："), "{text}");
    assert!(no_books.iter().all(|t| t["function"]["parameters"]["properties"]["replace"].is_object()) && text.contains("replace"));
}

/// A pending item is changed in place (this reply's card or an earlier one's of the conversation); a
/// decided card isn't; the earlier ones are listed for the model with their 编号.
#[test]
fn a_pending_item_is_replaced_in_its_place() {
    let p = crate::youzi::store::tests::memory_db();
    p.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed'), (1, 'local:x', 'X', 'completed'), (1, 'local:x', 'X', 'completed');").unwrap();
    let book = |creator: &str| Proposal {
        tool: ADD_WORK.into(),
        module: "books".into(),
        label: "新书".into(),
        choices: vec![Choice { title: "巴比伦塔".into(), fields: vec![Field { label: "作者".into(), before: None, after: creator.into(), long: false }], op: Op::AddWork { module: "books".into(), patch: json!({"title": "巴比伦塔", "creator": creator}) } }],
        more: 0,
        note: None,
    };
    let note = Proposal { tool: ADD_ENTRY.into(), module: "finance".into(), label: "记一笔收支".into(), choices: vec![Choice { title: "午饭 ¥35".into(), fields: vec![], op: Op::AddEntry { patch: json!({"amount": 3500}) } }], more: 0, note: None };
    add(&p, 1, &book("Moses Maimonides")).unwrap();
    add(&p, 1, &note).unwrap();
    // the earlier reply's card, with each item's 编号; a module this model may not see is left out
    let listed = card::pending_text(&p, &[1], |m| !m.starts_with("finance")).unwrap();
    assert!(listed.contains("- 编号 1-1 · 新书 · 巴比伦塔：作者 Moses Maimonides") && !listed.contains("午饭") && listed.contains("replace"), "{listed}");
    assert_eq!(card::pending_text(&p, &[2], |_| true).unwrap(), "");
    // 编号: only of this conversation's cards (`runs`) or this reply's; a bare number is this reply's
    assert_eq!(card::find_ref(&p, &[1], 3, "1-1").unwrap(), (1, 0, WRITE_WORK.to_string())); // (kept under its old name)
    assert_eq!(card::find_ref(&p, &[1], 3, "编号 1-2").unwrap().1, 1);
    assert!(card::find_ref(&p, &[], 3, "1-1").unwrap_err().contains("没有编号"));
    assert!(card::find_ref(&p, &[1], 3, "1-5").unwrap_err().contains("没有编号 1-5 这一条"));
    assert!(card::find_ref(&p, &[1], 3, "甲").is_err());
    add(&p, 3, &note).unwrap();
    assert_eq!(card::find_ref(&p, &[1], 3, "1").unwrap(), (3, 0, ADD_ENTRY.to_string()));
    // replaced in place: same position, the new lines, nothing added
    card::replace(&p, 1, 0, &book("特德·姜")).unwrap();
    let c = card_of(&p, 1).unwrap().unwrap();
    assert_eq!((c.items.len(), c.items[0].fields[0].after.as_str(), c.items[0].label.as_str()), (2, "特德·姜", "新书"));
    assert!(answer(WRITE_WORK, Ok(("1-1", 1, &book("特德·姜"))), true).text.starts_with("已把卡片里编号 1-1 那一条换成"));
    assert!(answer(WRITE_WORK, Ok(("3-2", 2, &book("特德·姜"))), false).text.contains("第 2 条，编号 3-2"));
    // decided: no more changes
    cancel(&p, 1).unwrap();
    assert!(card::find_ref(&p, &[1], 3, "1-1").unwrap_err().contains("已经确认或取消"));
    assert!(card::replace(&p, 1, 0, &book("甲")).is_err());
    assert_eq!(card::pending_text(&p, &[1], |_| true).unwrap(), "");
    // `replace` leaves the arguments
    assert_eq!(replacing(r#"{"title":"巴比伦塔","replace":"12-1"}"#), (Some("12-1".into()), r#"{"title":"巴比伦塔"}"#.into()));
    assert_eq!(replacing(r#"{"replace":2}"#).0.as_deref(), Some("2"));
    assert_eq!(replacing(r#"{"title":"x"}"#).0, None);
}

/// 书单检索 fills a 新书 unless the model named an author the found book doesn't have (同名书).
#[test]
fn a_lookup_of_another_work_leaves_the_models_author() {
    let found = |creator: &str| crate::youzi::skills::works::Work { title: "巴比伦塔".into(), original: None, creator: Some(creator.into()), country: Some("西班牙".into()), kind: Some("非虚构".into()), year: None, url: String::new(), site: String::new(), note: String::new() };
    let args = r#"{"kind":"book","title":"巴比伦塔","creator":"特德·姜","country":"美国"}"#;
    assert_eq!(with_work(args, Some(&found("Moses Maimonides"))), args);
    let same: Value = serde_json::from_str(&with_work(args, Some(&found("Ted Chiang 特德·姜")))).unwrap();
    assert_eq!((same["creator"].as_str(), same["country"].as_str()), (Some("Ted Chiang 特德·姜"), Some("西班牙")));
    // no author said: the lookup fills it
    let none: Value = serde_json::from_str(&with_work(r#"{"kind":"book","title":"巴比伦塔"}"#, Some(&found("Moses Maimonides")))).unwrap();
    assert_eq!(none["creator"].as_str(), Some("Moses Maimonides"));
}

#[test]
fn confirming_writes_the_ticked_items_in_one_undo_step() {
    let dir = crate::db::tests::temp_dir("act-confirm");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    st.with_db(|c| c.execute_batch("INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1); INSERT INTO todo_tasks (group_id, title, sort_order) VALUES (1, '交房租', 1);").map_err(crate::modules::common::err)).unwrap();
    st.youzi
        .with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err))
        .unwrap();
    let today = st.with_db(|c| todo::today(c)).unwrap();
    for (tool, args, q) in [
        (ADD_ENTRY, r#"{"amount": 35, "note": "午饭"}"#, "午饭 35"),
        (EDIT_TASK, r#"{"task": "交房租", "done": true}"#, "交房租做完了"),
        (ADD_ENTRY, r#"{"amount": 20}"#, "打车 20"),
    ] {
        let p = st.with_db(|c| propose(c, tool, args, q, &today)).unwrap();
        st.youzi.with_db(|c| add(c, 1, &p)).unwrap();
    }
    let pending = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
    assert_eq!((pending.items[0].tool.as_str(), pending.items[0].label.as_str()), (ADD_ENTRY, "记一笔收支"));
    let call = r#"{"action":"add","amount":40,"note":"午饭","replace":"1-1"}"#;
    let tool = crate::youzi::tools::write_operation("pomelo_write_entry", call).unwrap();
    let (reference, args) = replacing(call);
    let (run, pos, old) = st.youzi.with_db(|c| card::find_ref(c, &[1], 1, reference.as_deref().unwrap())).unwrap();
    assert_eq!(old, ADD_ENTRY);
    let proposal = st.with_db(|c| propose(c, tool, &args, "午饭 40", &today)).unwrap();
    st.youzi.with_db(|c| card::replace(c, run, pos, &proposal)).unwrap();
    let pending = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
    assert_eq!(pending.items[0].tool, ADD_ENTRY);
    assert!(pending.items[0].title.contains("40"));
    let n = |t: &str| st.with_db(|c| c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).map_err(crate::modules::common::err)).unwrap();
    let done = || st.with_db(|c| Ok(todo::task(c, 1)?.done)).unwrap();
    assert!(confirm(&st, 1, &[]).is_err());
    let picks = [Pick { position: 0, option: None, skip: vec![] }, Pick { position: 1, option: None, skip: vec![] }]; // the third unticked
    let card = confirm(&st, 1, &picks).unwrap();
    assert_eq!(card.state, "confirmed");
    assert_eq!(card.items.iter().map(|i| (i.checked, i.written.is_some())).collect::<Vec<_>>(), [(true, true), (true, true), (false, false)]);
    assert_eq!((n("fin_entries"), done()), (1, true));
    assert!(confirm(&st, 1, &picks[..1]).is_err()); // once only
    // one ⌘Z takes both back; the card then shows them as gone (the edit: back to how it was)
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：卡片里的 2 条"));
    assert_eq!((n("fin_entries"), done()), (0, false));
    let mut card = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
    st.with_db(|c| Ok(mark_gone(c, &mut card))).unwrap();
    assert!(card.items[..2].iter().all(|i| i.written.as_ref().unwrap().gone));
    crate::undo::step_back(&st, true).unwrap(); // redo: there again
    st.with_db(|c| Ok(mark_gone(c, &mut card))).unwrap();
    assert!(card.items[..2].iter().all(|i| !i.written.as_ref().unwrap().gone));
}

#[test]
fn an_edit_with_several_fits_waits_for_a_pick() {
    let dir = crate::db::tests::temp_dir("act-pick");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    st.with_db(|c| c.execute_batch("INSERT INTO fin_entries (flow, amount, currency, day, note) VALUES ('out', 3500, 'CNY', date('now', 'localtime'), '午饭'), ('out', 3000, 'CNY', date('now', 'localtime', '-1 day'), '午饭');").map_err(crate::modules::common::err)).unwrap();
    st.youzi
        .with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err))
        .unwrap();
    let today = st.with_db(|c| todo::today(c)).unwrap();
    let p = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"find": "午饭", "amount": 40}"#, "午饭改成 40", &today)).unwrap();
    assert_eq!(p.choices.len(), 2);
    assert!(p.choices[0].title.contains("午饭 ¥35：金额 ¥35 → ¥40"), "{}", p.choices[0].title); // newest first
    assert!(answer(EDIT_ENTRY, Ok(("1-1", 1, &p)), false).text.contains("找到 2 条可能是的"));
    st.youzi.with_db(|c| add(c, 1, &p)).unwrap();
    assert!(confirm(&st, 1, &[Pick { position: 0, option: None, skip: vec![] }]).unwrap_err().contains("还没选"));
    let card = confirm(&st, 1, &[Pick { position: 0, option: Some(1), skip: vec![] }]).unwrap();
    assert_eq!(card.items[0].chosen, Some(1));
    assert!(card.items[0].title.contains("¥30 → ¥40"), "{}", card.items[0].title);
    let amounts: Vec<i64> = st.with_db(|c| Ok(c.prepare("SELECT amount FROM fin_entries ORDER BY day DESC").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect())).unwrap();
    assert_eq!(amounts, [3500, 4000]);
    // a date says which one; nothing fits: the model is told to ask
    let one = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"find": "午饭", "on": "x", "amount": 50}"#, "昨天的午饭改成 50", &today)).unwrap();
    assert_eq!(one.choices.len(), 1);
    let none = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"find": "晚饭", "amount": 50}"#, "晚饭改成 50", &today)).unwrap_err();
    assert!(none.contains("请问 Elen"), "{none}");
}

#[test]
fn edit_entry_finds_and_clears_an_uncategorized_kind() {
    let c = seeded();
    write(&c, EDIT_ENTRY, r#"{"was":1,"kind":"交通"}"#, "一块钱的改成交通");
    c.execute("INSERT INTO fin_entries (flow, amount, currency, day) VALUES ('out', 100, 'CNY', date('now', 'localtime'))", []).unwrap();
    write(&c, EDIT_ENTRY, r#"{"find":"未分类","was":1,"amount":2}"#, "未分类的一块改成两块");
    let (p, _) = write(&c, EDIT_ENTRY, r#"{"was":1,"kind":"未分类"}"#, "交通那笔取消分类");
    assert_eq!((field(&p, "分类").before.as_deref(), field(&p, "分类").after.as_str()), (Some("交通"), "未分类"));
}

#[test]
fn every_module_adds_and_edits_with_its_own_rules() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    // 钱来钱往
    let (p, _) = write(&c, EDIT_ENTRY, r#"{"was": 1, "kind": "交通"}"#, "那笔 1 块的改成交通");
    assert_eq!((field(&p, "分类").before.as_deref(), field(&p, "分类").after.as_str()), (Some("未分类"), "交通"));
    c.execute("INSERT INTO fin_accounts (name, currency, sort_order) VALUES ('招行', 'CNY', 1)", []).unwrap();
    let (p, w) = write(&c, SET_BALANCE, r#"{"account": "招行", "amount": 1200.5}"#, "招行余额 1200.5");
    assert_eq!((field(&p, "余额").before.as_deref(), field(&p, "余额").after.as_str(), w.kind.as_str()), (Some("（空）"), "¥1,200.50", "account"));
    assert!(propose(&c, SET_BALANCE, r#"{"account": "花旗", "amount": 1}"#, "x", &today).unwrap_err().contains("招行"));

    // 一步一步: done, a progress amount, dates, groups, a subtask
    let (_, w) = write(&c, ADD_TASK, r#"{"title": "写论文"}"#, "新任务 写论文");
    let (p, _) = write(&c, ADD_TASK, r#"{"title": "列提纲", "parent": "论文"}"#, "给写论文加个子任务列提纲");
    assert_eq!((p.label.as_str(), field(&p, "在").after.as_str()), ("加子任务", "生活 / 写论文"));
    let (p, _) = write(&c, EDIT_TASK, r#"{"task": "写论文", "group": "学业", "due_date": "x"}"#, "写论文挪到学业，下周五截止");
    assert_eq!(field(&p, "在").after, "学业");
    assert!(field(&p, "时间").after.starts_with("截止"));
    let (p, _) = write(&c, EDIT_TASK, r#"{"task": "列提纲", "done": true}"#, "列提纲做完了");
    assert_eq!(field(&p, "状态").after, format!("已完成（{}）", today.replace('-', "/")));
    assert!(todo::task(&c, w.id).unwrap().done); // its only subtask done: the parent too
    assert!(propose(&c, EDIT_TASK, r#"{"task": "列提纲", "done": true}"#, "x", &today).unwrap_err().contains("没找到")); // done ones aren't looked at
    let prog = todo::create_task(&c, serde_json::from_value(json!({"groupId": 1, "title": "背单词", "taskType": "progress", "target": 100, "unit": "个"})).unwrap()).unwrap();
    let (p, _) = write(&c, EDIT_TASK, r#"{"task": "背单词", "amount": 30}"#, "背单词记 30");
    assert_eq!((field(&p, "状态").before.as_deref(), field(&p, "状态").after.as_str()), (Some("0 / 100个"), "30 / 100个"));
    assert_eq!(todo::task_view(&c, prog.id).unwrap().count, 30);

    // 投石问路
    let (p, w) = write(&c, ADD_JOB, r#"{"company": "甲公司", "position": "产品经理", "status": "已投递"}"#, "投了甲公司的产品经理");
    assert!(field(&p, "进度").after.starts_with("已投递"));
    let (p, _) = write(&c, EDIT_JOB, r#"{"job": "甲公司", "status": "面试", "note": "一面在周五"}"#, "甲公司进面试了");
    assert!(field(&p, "进度").before.as_deref().unwrap().starts_with("已投递") && field(&p, "进度").after.starts_with("面试"));
    assert_eq!(jobs::job(&c, w.id, &today).unwrap().note.as_deref(), Some("一面在周五"));
    write(&c, EDIT_JOB, r#"{"job": "产品经理", "note": "二面"}"#, "x");
    assert_eq!(jobs::job(&c, w.id, &today).unwrap().note.as_deref(), Some("一面在周五\n二面")); // added below
    assert!(propose(&c, EDIT_JOB, r#"{"job": "甲公司", "status": "终面"}"#, "x", &today).unwrap_err().contains("没有「终面」"));
    let (p, _) = write(&c, ADD_JOB, r#"{"company": "戊公司", "status": "投了"}"#, "投了戊公司");
    assert!(field(&p, "进度").after.starts_with("已投递"), "{:?}", p.choices[0].fields);
    assert!(propose(&c, ADD_JOB, r#"{"company": "己公司", "status": "终面"}"#, "x", &today).unwrap_err().contains("没有「终面」"));
    let (p, _) = write(&c, ADD_JOB, r#"{"company": "庚公司"}"#, "投了庚公司"); // no step given, but 投了 said
    assert!(field(&p, "进度").after.starts_with("已投递"));
    // a date the model got wrong: the card uses Rust's, and the model is told
    let p = propose(&c, EDIT_JOB, r#"{"job": "甲公司", "status": "Offer", "day": "2020-01-01"}"#, "甲公司下周三拿到 offer", &today).unwrap();
    assert!(answer(EDIT_JOB, Ok(("1-1", 1, &p)), false).text.contains("问题里的日期是"));

    // 摸鱼读读 · 好奇看看
    let (_, w) = write(&c, ADD_WORK, r#"{"kind": "book", "title": "《三体》", "status": "todo"}"#, "想读《三体》");
    assert!(propose(&c, ADD_WORK, r#"{"kind": "book", "title": "三体"}"#, "x", &today).unwrap_err().contains("已经在摸鱼读读里了"));
    let (p, _) = write(&c, EDIT_WORK, r#"{"kind": "book", "title": "三体", "status": "done", "rating": 5}"#, "读完了《三体》五星");
    assert_eq!((field(&p, "状态").after.as_str(), field(&p, "星级").after.as_str()), ("读完了", "5 星"));
    assert_eq!(books::get(&c, w.id).unwrap().finished_year.as_deref(), Some(&today[..4])); // the module's own rule
    assert!(propose(&c, EDIT_WORK, r#"{"kind": "film", "title": "三体", "status": "done"}"#, "x", &today).is_err());

    // 随意画画: the next lesson not done, or one by its number
    let course = drawing::create_course(&c, serde_json::from_value(json!({"name": "素描入门"})).unwrap()).unwrap().id;
    for (code, title) in [("1", "线条"), ("2", "明暗"), ("3", "构图")] {
        drawing::create_lesson(&c, course, serde_json::from_value(json!({"code": code, "title": title})).unwrap()).unwrap();
    }
    let (p, _) = write(&c, FINISH_LESSON, r#"{"course": "素描"}"#, "画完了素描");
    assert_eq!(field(&p, "课节").after, "1 线条");
    assert!(propose(&c, FINISH_LESSON, r#"{"course":"素描入门","lesson":"第1课"}"#, "x", &today).unwrap_err().contains("只找未完成课节"));
    let (p, _) = write(&c, FINISH_LESSON, r#"{"course": "素描入门", "lesson": "第3课"}"#, "x");
    assert_eq!((field(&p, "课节").after.as_str(), field(&p, "状态").after.as_str()), ("3 构图", "画完了"));

    // 出门走走
    let (_, w) = write(&c, ADD_TRIP, r#"{"name": "东京五天", "depart_on": "x"}"#, "新出行 东京五天，下周五出发");
    assert_eq!(packing::trip(&c, w.id).unwrap().depart_on, Some(read::date_in("下周五", &today).unwrap()));
    let (p, _) = write(&c, EDIT_TRIP, r#"{"add": ["雨伞", "充电宝"]}"#, "加上雨伞、充电宝");
    assert_eq!(field(&p, "加上").after, "雨伞、充电宝");
    let (p, _) = write(&c, EDIT_TRIP, r#"{"trip": "东京", "pack": ["雨伞", "护照"], "add": ["雨伞"]}"#, "装好了雨伞");
    assert_eq!(field(&p, "装好").after, "雨伞");
    assert!(answer(EDIT_TRIP, Ok(("1-1", 1, &p)), false).text.contains("没找到（或已经装好了）：护照"));
    assert_eq!(packing::trip(&c, w.id).unwrap().packed, 1);

    // 念念不忘: the changes marked
    let (_, w) = write(&c, ADD_NOTE, r#"{"content": "周末去看了两套房 #租房"}"#, "记一下：周末去看了两套房 #租房");
    let (p, _) = write(&c, EDIT_NOTE, r#"{"find": "看了两套房", "old": "两套", "new": "三套"}"#, "笔记里的两套改成三套");
    let f = field(&p, "内容");
    assert!(f.long && f.before.as_deref() == Some("周末去看了两套房 #租房") && f.after == "周末去看了三套房 #租房");
    assert_eq!(notes::get(&c, w.id).unwrap().content, "周末去看了三套房 #租房");
    assert!(propose(&c, EDIT_NOTE, r#"{"find": "看了", "old": "四套", "new": "五套"}"#, "x", &today).is_err());
}

/// 见字如面: 润色 swaps a passage, 续写 adds after it; the card shows only that part; a card's two edits of one
/// article follow each other and go in one ⌘Z; a locked article or one in the trash is never found nor written.
#[test]
fn articles_are_polished_and_continued_in_one_undo_step() {
    let dir = crate::db::tests::temp_dir("act-articles");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let make = |content: &str| st.with_db(|c| Ok(articles::create(c, serde_json::from_value(json!({ "content": content })).unwrap())?.id)).unwrap();
    let tokyo = make("# 东京的第三天\n#旅行 早上很早就醒了。\n\n去了筑地市场。");
    let secret = make("# 给小林的信\n#私人 东京见");
    let gone = make("# 东京草稿\n不要了");
    st.with_db(|c| {
        articles::set_locked(c, secret, true, &crate::modules::vault::test_key())?;
        articles::trash(c, gone)
    })
    .unwrap();
    st.youzi
        .with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err))
        .unwrap();
    let today = st.with_db(|c| todo::today(c)).unwrap();
    let propose_on = |args: Value| st.with_db(|c| propose(c, EDIT_ARTICLE, &args.to_string(), "x", &today));
    let text = || st.with_db(|c| Ok(articles::get(c, tokyo, None)?.content)).unwrap();
    let original = "# 东京的第三天\n#旅行 早上很早就醒了。\n\n去了筑地市场。";
    // 润色: by words of its title (the trashed 「东京草稿」 isn't looked at)
    let p = propose_on(json!({ "find": "东京", "old": "早上很早就醒了。", "new": "天没亮就醒了。" })).unwrap();
    assert_eq!((p.label.as_str(), p.choices.len()), ("润色文章", 1));
    let f = field(&p, "内容");
    assert_eq!((f.long, f.before.as_deref(), f.after.as_str()), (true, Some("…#旅行 早上很早就醒了。…"), "…#旅行 天没亮就醒了。…"));
    assert!(p.choices[0].title.starts_with("《东京的第三天》：") && p.choices[0].title.contains("内容改了"), "{}", p.choices[0].title);
    // 续写: at the end, by its 编号
    let q = propose_on(json!({ "id": tokyo, "append": "下午去了浅草寺。" })).unwrap();
    assert_eq!((q.label.as_str(), field(&q, "内容").after.as_str()), ("续写文章", "…去了筑地市场。\n\n下午去了浅草寺。"));
    assert_eq!(text(), original); // proposing writes nothing
    // never a locked one or the trash
    assert!(propose_on(json!({ "id": secret, "append": "x" })).unwrap_err().contains("加密的、废纸篓里的不能改"));
    assert!(propose_on(json!({ "id": gone, "append": "x" })).is_err());
    assert!(propose_on(json!({ "find": "给小林的信", "append": "x" })).is_err());
    let locked = ops::Rewrite { append: Some("x".into()), ..Default::default() };
    assert!(st.with_db(|c| ops::apply(c, &Op::EditArticle { id: secret, edit: locked.clone() }, &today)).unwrap_err().contains("加密"));
    assert!(st.with_db(|c| ops::apply(c, &Op::EditArticle { id: gone, edit: locked }, &today)).unwrap_err().contains("废纸篓"));
    assert!(propose_on(json!({ "find": "东京的第三天", "old": "没有这句", "new": "y" })).unwrap_err().contains("read"));
    // both on the card, confirmed: the second on the first's text, one ⌘Z for both
    st.youzi.with_db(|c| add(c, 1, &p).and_then(|_| add(c, 1, &q))).unwrap();
    let card = confirm(&st, 1, &[Pick { position: 0, option: None, skip: vec![] }, Pick { position: 1, option: None, skip: vec![] }]).unwrap();
    assert_eq!(card.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["润色文章", "续写文章"]);
    assert_eq!(text(), "# 东京的第三天\n#旅行 天没亮就醒了。\n\n去了筑地市场。\n\n下午去了浅草寺。");
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：卡片里的 2 条"));
    assert_eq!(text(), original);
    // a new one
    let n = st.with_db(|c| propose(c, ADD_ARTICLE, r##"{"content": "# 京都\n#旅行 下雨了"}"##, "x", &today)).unwrap();
    assert_eq!((n.label.as_str(), n.choices[0].title.as_str(), field(&n, "标签").after.as_str(), field(&n, "内容").after.as_str()), ("写一篇文章", "《京都》", "#旅行", "# 京都\n#旅行 下雨了"));
}

#[test]
fn words_find_their_records() {
    let items = vec!["交房租", "交房租提醒", "写论文初稿", "论文答辩"];
    let fit = |q: &str| make::fit(items.clone(), |s| s.to_string(), q);
    assert_eq!(fit("交房租"), ["交房租"]); // the whole name wins
    assert_eq!(fit("论文"), ["写论文初稿", "论文答辩"]);
    assert_eq!(fit("论文 初稿"), ["写论文初稿"]);
    assert_eq!(fit("写论文的初稿"), ["写论文初稿"]); // most character pairs
    assert!(fit("买菜").is_empty());
}

#[test]
fn the_mock_model_proposes_by_plain_patterns() {
    let today = "2026-10-14";
    let calls = |q: &str| mock_calls(q, "支出分类 餐饮、交通；收入分类 工资", today).into_iter().map(|(t, a)| format!("{t} {a}")).collect::<Vec<_>>();
    assert_eq!(calls("午饭 35，昨天打车 20").len(), 2);
    assert_eq!(calls("把水果、点心的备注改成妈妈"), [r#"pomelo_write_entry {"action":"edit","find":"水果","note":"妈妈"}"#, r#"pomelo_write_entry {"action":"edit","find":"点心","note":"妈妈"}"#]);
    assert_eq!(calls("把任务写论文的说明改成核对"), [r#"pomelo_write_task {"action":"edit","note":"核对","task":"写论文"}"#]);
    assert_eq!(calls("把投递甲公司的备注改成核对"), [r#"pomelo_write_job {"action":"edit","job":"甲公司","new_note":"核对"}"#]);
    assert_eq!(calls("把书《旧书》的名称改成新书"), [r#"pomelo_write_work {"action":"edit","kind":"book","new_title":"新书","title":"旧书"}"#]);
    assert_eq!(calls("把出行甲地的名称改成乙地"), [r#"pomelo_write_trip {"action":"edit","name":"乙地","trip":"甲地"}"#]);
    assert_eq!(calls("给写论文加个子任务列提纲"), [r#"pomelo_write_task {"action":"add","parent":"写论文","title":"列提纲"}"#]);
    assert_eq!(calls("交房租做完了"), [r#"pomelo_write_task {"action":"edit","done":true,"task":"交房租"}"#]);
    assert_eq!(calls("昨天交房租做完了"), [r#"pomelo_write_task {"action":"edit","day":"2026-10-13","done":true,"task":"交房租"}"#]);
    assert_eq!(calls("甲公司进面试了"), [r#"pomelo_write_job {"action":"edit","job":"甲公司","status":"面试"}"#]);
    assert_eq!(calls("读完了《三体》五星"), [r#"pomelo_write_work {"action":"edit","kind":"book","rating":5,"status":"done","title":"三体"}"#]);
    assert_eq!(calls("想看《沙丘》"), [r#"pomelo_write_work {"action":"add","kind":"film","status":"todo","title":"沙丘"}"#]);
    assert_eq!(calls("把昨天的午饭改成 40"), [r#"pomelo_write_entry {"action":"edit","amount":40.0,"find":"午饭","on":"2026-10-13"}"#]);
    assert_eq!(calls("招行余额 5000"), [r#"pomelo_set_balance {"account":"招行","amount":5000.0}"#]);
    assert_eq!(calls("装好了雨伞、护照"), [r#"pomelo_write_trip {"action":"edit","pack":["雨伞","护照"]}"#]);
    assert_eq!(calls("笔记里的两套改成三套"), [r#"pomelo_write_note {"action":"edit","find":"两套","new":"三套","old":"两套"}"#]);
    assert_eq!(calls("续写《东京的第三天》：下午去了浅草寺"), [r#"pomelo_write_article {"action":"edit","append":"下午去了浅草寺","find":"东京的第三天"}"#]);
    assert_eq!(calls("把文章《东京的第三天》里的早上改成清晨"), [r#"pomelo_write_article {"action":"edit","find":"东京的第三天","new":"清晨","old":"早上"}"#]);
    assert_eq!(calls("写一篇文章：# 京都"), [r##"pomelo_write_article {"action":"add","content":"# 京都"}"##]);
    assert!(calls("推荐几本像《三体》的书").is_empty());
    // 改卡片: the pending item of that book (the listing in the system message), else a new one
    assert_eq!(calls("《巴比伦塔》是特德·姜写的"), [r#"pomelo_write_work {"action":"add","creator":"特德·姜","kind":"book","title":"巴比伦塔"}"#]);
    let listed = mock_calls("《巴比伦塔》是特德·姜写的", "【还没确认的卡片】…\n- 编号 12-1 · 新书 · 《巴比伦塔》：作者 Moses Maimonides\n", today);
    assert_eq!(listed[0].1["replace"], "12-1");
    assert!(calls("这周做完了什么").is_empty());
}

/// What the write tools take in the prompt (the estimate): cargo test tool_sizes -- --ignored --nocapture
#[test]
#[ignore]
fn tool_sizes() {
    let all = tools(&Access::default());
    let est = |v: &Value| crate::youzi::context::estimate(&v.to_string());
    for t in &all {
        println!("{} {}", t["function"]["name"], est(t));
    }
    println!("total {} (read tools {})", est(&json!(all)), crate::youzi::context::estimate(&serde_json::to_string(&crate::youzi::data::tools(&Access::default())).unwrap()) - est(&json!(all)));
}

#[test]
fn a_folder_or_page_goes_into_the_knowledge_base_only_when_confirmed() {
    use crate::youzi::knowledge;
    let dir = crate::db::tests::temp_dir("act-kb");
    let src = crate::db::tests::temp_dir("act-kb-src");
    std::fs::create_dir_all(src.join("子")).unwrap();
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let root = st.paths.root.clone();
    let err = crate::modules::common::err;
    st.youzi.with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(err)).unwrap();
    let prep = |args: Value, page: Option<kb::Page>| st.youzi.with_db(|c| kb::prepare(c, &args, &root, page));
    assert!(prep(json!({ "folder": src.to_string_lossy() }), None).unwrap_err().contains("还没有知识库"));
    st.youzi.with_db(|c| knowledge::create_library(c, "工作").and_then(|_| knowledge::create_library(c, "读书"))).unwrap();
    // which library: none named among two → 缺 (asked); one that isn't there; Pomelo's own data; folders that overlap
    let e = prep(json!({ "folder": src.to_string_lossy() }), None).unwrap_err();
    assert!(e.starts_with("缺：加到哪个库（现有：工作、读书）"), "{e}");
    assert_eq!(kb::answer(Err(e), 1).state, "missing");
    assert!(prep(json!({ "folder": src.to_string_lossy(), "library": "旅行" }), None).unwrap_err().contains("没有叫「旅行」的库"));
    assert!(prep(json!({ "folder": root.to_string_lossy(), "library": "工作" }), None).unwrap_err().contains("Pomelo 自己的数据"));
    let (item, title, fields) = prep(json!({ "folder": src.to_string_lossy(), "library": "工作" }), None).unwrap();
    assert_eq!(fields.iter().map(|f| f.label.as_str()).collect::<Vec<_>>(), ["库", "文件夹"]);
    assert_eq!(fields[0].after, "工作");
    let page = kb::Page { url: "https://example.com/a".into(), title: "一篇文章".into(), text: "正文".into() };
    let (web, _, web_fields) = prep(json!({ "url": page.url, "library": "读书" }), Some(page.clone())).unwrap();
    assert_eq!(web_fields[1].after, "一篇文章");
    let sources = || st.youzi.with_db(|c| c.query_row("SELECT count(*) FROM kb_sources", [], |r| r.get::<_, i64>(0)).map_err(err)).unwrap();
    assert_eq!(sources(), 0); // proposing adds nothing
    st.youzi.with_db(|c| kb::add(c, 1, &item, &title, &fields).and_then(|_| kb::add(c, 1, &web, "一篇文章", &web_fields))).unwrap();
    let card = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
    assert_eq!(card.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), [kb::LABEL, kb::LABEL]);
    // a nested folder in the same library: refused when proposed (the card's isn't added yet, so only at confirming)
    let card = confirm(&st, 1, &[Pick { position: 0, option: None, skip: vec![] }, Pick { position: 1, option: None, skip: vec![] }]).unwrap();
    assert_eq!(sources(), 2);
    assert!(card.items.iter().all(|i| i.written.as_ref().is_some_and(|w| w.kind == kb::KIND && !w.gone)));
    assert!(prep(json!({ "folder": src.join("子").to_string_lossy(), "library": "工作" }), None).unwrap_err().contains("重叠"));
    // one ⌘Z takes both back; the card shows them as gone
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：加进知识库"));
    assert_eq!(sources(), 0);
    let card = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
    assert!(card.items.iter().all(|i| i.written.as_ref().unwrap().gone));
}

/// 开子对话 (2.0 P6): proposed with nothing it wasn't given, maybe from a template; changed on the card; made only when
/// confirmed, in one ⌘Z.
#[test]
fn a_side_conversation_is_made_only_when_confirmed() {
    use crate::youzi::library::{self, Setup, TemplateInput};
    let dir = crate::db::tests::temp_dir("act-side");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let err = crate::modules::common::err;
    st.youzi.with_db(|c| c.execute_batch("INSERT INTO runs (session_id, model, model_name, state) VALUES ((SELECT id FROM sessions WHERE kind = 'main'), 'local:x', 'X', 'completed');").map_err(err)).unwrap();
    let run: i64 = st.youzi.with_db(|c| c.query_row("SELECT max(id) FROM runs", [], |r| r.get(0)).map_err(err)).unwrap();
    let prep = |args: Value| st.youzi.with_db(|c| side::prepare(c, &args));
    // the mock model asks for one
    assert_eq!(side::mock_call("开个雅思口语考官").unwrap()["name"], "雅思口语考官");
    assert!(side::mock_call("开个会").is_some() && side::mock_call("今天开会吗").is_none());
    // no name → 缺; a group that isn't one; a template that isn't there
    assert_eq!(side::answer(prep(json!({ "prompt": "x" })).map(|(_, t, f)| (1, t, f)), run, false).state, "missing");
    assert!(prep(json!({ "name": "考官", "tools": ["开子对话"] })).unwrap_err().contains("没有「开子对话」这个技能"));
    assert!(prep(json!({ "name": "考官", "template": "老师" })).unwrap_err().contains("没有叫「老师」的模板"));
    // nothing given: nothing on
    let (item, title, fields) = prep(json!({ "name": "  雅思  口语考官 ", "prompt": "你是考官" })).unwrap();
    assert_eq!((title.as_str(), item.setup.clone()), ("雅思 口语考官", Setup::default()));
    assert_eq!(fields.iter().map(|f| f.label.as_str()).collect::<Vec<_>>(), ["提示词"]);
    // from a template (named, or called what it is), the call's own on top
    st.youzi.with_db(|c| library::save_template(c, None, &TemplateInput { name: "口语陪练".into(), prompt: "陪我练口语".into(), icon: Some("i:mic".into()), setup: Setup { persona: true, tools: vec!["web".into()], ..Default::default() } })).unwrap();
    let (t, _, f) = prep(json!({ "name": "口语陪练" })).unwrap();
    assert_eq!((t.prompt.as_str(), t.icon.as_deref(), t.setup.persona, t.setup.tools.clone()), ("陪我练口语", Some("i:mic"), true, ["ask", "works", "online"].map(String::from).to_vec()));
    assert_eq!(f.iter().map(|f| f.label.as_str()).collect::<Vec<_>>(), ["提示词", "开着", "技能"]);
    let (t, _, _) = prep(json!({ "name": "考官", "template": "口语陪练", "persona": false, "memo_read": true, "tools": ["查数据", "ask"] })).unwrap();
    assert_eq!((t.name.as_str(), t.setup.persona, t.setup.memo_read, t.setup.tools.clone()), ("考官", false, true, vec!["records".to_string(), "ask".to_string()]));
    // one of my skills, by its name
    let own = st.youzi.with_db(|c| crate::youzi::skills::mine::save(c, None, "---\nname: ielts\ndescription: d\n---", &[])).unwrap();
    assert_eq!(prep(json!({ "name": "考官", "tools": ["ielts", "问我"] })).unwrap().0.setup.tools, ["ask".to_string(), format!("my:{own}")]);
    // into the card; nothing made yet
    let sides = || st.youzi.with_db(|c| library::list(c)).unwrap();
    st.youzi.with_db(|c| side::add(c, run, &item, &title, &fields)).unwrap();
    assert!(sides().is_empty());
    // a card kept from before 2.1.4 (its tool's old name): read, found by its 编号 for `replace`, changed and confirmed alike
    st.youzi.with_db(|c| c.execute("UPDATE card_items SET tool = 'talk_side_open' WHERE run_id = ?1", [run]).map_err(err)).unwrap();
    assert_eq!(st.youzi.with_db(|c| card::find_ref(c, &[], run, "1")).unwrap(), (run, 0, side::TOOL.to_string()));
    st.youzi.with_db(|c| side::replace(c, run, 0, &item, &title, &fields)).unwrap();
    st.youzi.with_db(|c| c.execute("UPDATE card_items SET tool = 'talk_side_open' WHERE run_id = ?1", [run]).map_err(err)).unwrap();
    let card = st.youzi.with_db(|c| card_of(c, run)).unwrap().unwrap();
    assert_eq!((card.items[0].label.as_str(), card.items[0].side.as_ref().map(|s| s.name.as_str())), (side::LABEL, Some("雅思 口语考官")));
    // ticks from before 2.2.2 read as today's
    let old = side::Item { setup: Setup { tools: vec!["web".into()], ..Default::default() }, ..item.clone() };
    st.youzi.with_db(|c| side::replace(c, run, 0, &old, &title, &fields)).unwrap();
    assert_eq!(st.youzi.with_db(|c| card_of(c, run)).unwrap().unwrap().items[0].side.as_ref().unwrap().setup.tools, ["ask", "works", "online"]);
    // changed on the card (checked: a prompt too long is refused)
    let changed = side::Item { setup: Setup { memo_read: true, tools: vec!["ask".into(), "records".into(), "kb".into()], ..Default::default() }, ..item.clone() };
    st.youzi.with_db(|c| side::edit(c, run, 0, changed)).unwrap();
    assert!(st.youzi.with_db(|c| side::edit(c, run, 0, side::Item { prompt: "字".repeat(20_001), ..item.clone() })).is_err());
    let card = st.youzi.with_db(|c| card_of(c, run)).unwrap().unwrap();
    assert_eq!(card.items[0].side.as_ref().unwrap().setup.tools, ["records", "ask"]); // only tickable groups, in order
    // confirmed: made as on the card; one ⌘Z takes it back and the card shows it gone
    let card = confirm(&st, run, &[Pick { position: 0, option: None, skip: vec![] }]).unwrap();
    let made = sides();
    assert_eq!((made.len(), made[0].title.as_str(), made[0].setup.memo_read, made[0].prompt.as_str()), (1, "雅思 口语考官", true, "你是考官"));
    assert_eq!(card.items[0].written.as_ref().map(|w| (w.kind.as_str(), w.id, w.gone)), Some((side::KIND, made[0].id, false)));
    assert!(st.youzi.with_db(|c| side::edit(c, run, 0, item.clone())).is_err()); // decided
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：开子对话"));
    assert!(sides().is_empty());
    assert!(st.youzi.with_db(|c| card_of(c, run)).unwrap().unwrap().items[0].written.as_ref().unwrap().gone);
}

#[test]
fn model_write_actions_keep_internal_card_names() {
    let c = seeded();
    let y = crate::youzi::store::tests::memory_db();
    y.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").unwrap();
    let today = todo::today(&c).unwrap();
    for (name, add_question, edit_question, add_kind, edit_kind) in [
        ("pomelo_write_entry", "午饭 35", "把午饭改成 40", ADD_ENTRY, EDIT_ENTRY),
        ("pomelo_write_task", "新任务交房租", "交房租做完了", WRITE_TASK, WRITE_TASK),
        ("pomelo_write_job", "投了甲公司的产品经理", "给甲公司加个备注已跟进", ADD_JOB, EDIT_JOB),
        ("pomelo_write_work", "想读《三体》", "读完了《三体》五星", WRITE_WORK, WRITE_WORK),
        ("pomelo_write_trip", "新出行京都三天", "带上雨伞", ADD_TRIP, EDIT_TRIP),
        ("pomelo_write_note", "记个笔记买两套", "笔记里的买两套改成买三套", ADD_NOTE, EDIT_NOTE),
        ("pomelo_write_article", "写一篇文章：# 京都", "续写《京都》：下午看展", ADD_ARTICLE, EDIT_ARTICLE),
    ] {
        for (action, question, expected) in [("add", add_question, add_kind), ("edit", edit_question, edit_kind)] {
            let calls = mock_calls(question, "", &today);
            assert_eq!(calls.len(), 1, "{question}");
            assert_eq!((calls[0].0, calls[0].1["action"].as_str()), (name, Some(action)));
            let arguments = calls[0].1.to_string();
            assert!(crate::youzi::tools::missing(name, &arguments, true).is_none());
            let internal = crate::youzi::tools::write_operation(name, &arguments).unwrap();
            assert_eq!(internal, expected);
            let p = propose(&c, internal, &arguments, question, &today).unwrap_or_else(|e| panic!("{name} {action}: {e}"));
            let n = add(&y, 1, &p).unwrap();
            assert_eq!(card_of(&y, 1).unwrap().unwrap().items[n - 1].tool, expected);
            if action == "add" { ops::apply(&c, &p.choices[0].op, &today).unwrap(); }
        }
    }
}

#[test]
fn entry_edits_across_dates_share_one_card_and_undo() {
    let dir = crate::db::tests::temp_dir("act-entry-notes");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    st.with_db(|c| c.execute_batch("INSERT INTO fin_entries (flow, amount, currency, day, note) VALUES
        ('out', 3500, 'CNY', '2026-10-01', '水果'),
        ('out', 2000, 'CNY', '2026-05-01', '点心'),
        ('out', 2000, 'CNY', '2026-04-01', '点心');").map_err(crate::modules::common::err)).unwrap();
    st.youzi.with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err)).unwrap();
    let today = "2026-10-15";
    let p = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"action":"edit","find":"水果","was":35,"note":"妈妈"}"#, "x", today)).unwrap();
    let q = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"find":"点心","was":20,"note":"妈妈"}"#, "x", today)).unwrap();
    assert_eq!(q.choices.len(), 2);
    assert_eq!(q.choices[0].op.target(), Some(("entry", 2)));
    assert_eq!(field(&p, "备注").before.as_deref(), Some("水果"));
    assert_eq!(field(&q, "备注").after, "妈妈");
    st.youzi.with_db(|c| add(c, 1, &p).and_then(|_| add(c, 1, &q))).unwrap();
    let remarks = || st.with_db(|c| Ok((1..=3).map(|id| finance::entry(c, id).unwrap().note.unwrap()).collect::<Vec<_>>())).unwrap();
    assert_eq!(remarks(), ["水果", "点心", "点心"]);
    confirm(&st, 1, &[Pick { position: 0, option: None, skip: vec![] }, Pick { position: 1, option: Some(0), skip: vec![] }]).unwrap();
    assert_eq!(remarks(), ["妈妈", "妈妈", "点心"]);
    crate::undo::step_back(&st, false).unwrap();
    assert_eq!(remarks(), ["水果", "点心", "点心"]);
    assert!(st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"on":"2026-10-01","find":"点心","note":"妈妈"}"#, "x", today)).is_err());
    st.with_db(|c| c.execute("INSERT INTO fin_entries (flow, amount, currency, day, note) VALUES ('out', 2000, 'CNY', '2026-10-01', '点心')", []).map(|_| ()).map_err(crate::modules::common::err)).unwrap();
    let recent = st.with_db(|c| propose(c, EDIT_ENTRY, r#"{"find":"点心","was":20,"note":"妈妈"}"#, "x", today)).unwrap();
    assert_eq!(recent.choices.len(), 1);
    assert_eq!(recent.choices[0].op.target(), Some(("entry", 4)));
}

#[test]
fn entry_note_flow_and_currency_edits() {
    let c = seeded();
    let (_, w) = write(&c, ADD_ENTRY, r#"{"amount":35,"kind":"餐饮","note":"水果","currency":"CNY"}"#, "x");
    let today = todo::today(&c).unwrap();
    assert!(propose(&c, EDIT_ENTRY, r#"{"find":"水果","flow":"in"}"#, "x", &today).unwrap_err().contains("新分类"));
    assert!(propose(&c, EDIT_ENTRY, r#"{"find":"水果","flow":"in","kind":"餐饮"}"#, "x", &today).unwrap_err().contains("分类"));
    let (p, _) = write(&c, EDIT_ENTRY, r#"{"find":"水果","flow":"in","kind":"工资","currency":"JPY","note":null}"#, "x");
    assert_eq!(field(&p, "收支").after, "收入");
    assert_eq!(field(&p, "分类").after, "工资");
    assert_eq!(field(&p, "金额").after, "JP¥35");
    assert_eq!(finance::entry(&c, w.id).unwrap().note.as_deref(), Some("水果"));
    let (p, _) = write(&c, EDIT_ENTRY, r#"{"find":"水果","note":""}"#, "x");
    assert_eq!((field(&p, "备注").before.as_deref(), field(&p, "备注").after.as_str()), (Some("水果"), "（空）"));
    assert_eq!(finance::entry(&c, w.id).unwrap().note, None);
}

#[test]
fn task_job_work_and_trip_metadata_edits() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (_, task) = write(&c, ADD_TASK, r#"{"title":"写提纲","note":"初稿"}"#, "x");
    write(&c, EDIT_TASK, r#"{"task":"写提纲","done":true}"#, "x");
    let (_, open) = write(&c, ADD_TASK, r#"{"title":"写提纲"}"#, "x");
    let (p, _) = write(&c, EDIT_TASK, r#"{"task":"写提纲","title":"写摘要"}"#, "x");
    assert_eq!(p.choices[0].op.target(), Some(("task", open.id)));
    let (p, _) = write(&c, EDIT_TASK, r#"{"task":"写提纲","title":"写大纲","note":"已核对"}"#, "x");
    assert_eq!(field(&p, "任务").after, "写大纲");
    assert_eq!(field(&p, "内容").before.as_deref(), Some("初稿"));
    let t = todo::task(&c, task.id).unwrap();
    assert_eq!((t.done, t.title.as_str(), t.note.as_deref()), (true, "写大纲", Some("已核对")));

    let (_, job) = write(&c, ADD_JOB, r#"{"company":"甲公司","position":"实习","location":"甲城","channel":"官网","note":"初稿"}"#, "x");
    let (p, _) = write(&c, EDIT_JOB, r#"{"job":"甲公司","company":"乙公司","position":"分析员","location":"乙城","channel":"内推","new_note":"已核对"}"#, "x");
    for (label, old, new) in [("公司","甲公司","乙公司"), ("岗位","实习","分析员"), ("地点","甲城","乙城"), ("渠道","官网","内推"), ("备注","初稿","已核对")] {
        assert_eq!((field(&p, label).before.as_deref(), field(&p, label).after.as_str()), (Some(old), new));
    }
    assert_eq!(jobs::job(&c, job.id, &today).unwrap().note.as_deref(), Some("已核对"));
    write(&c, EDIT_JOB, r#"{"job":"乙公司","note":"再跟进"}"#, "x");
    assert_eq!(jobs::job(&c, job.id, &today).unwrap().note.as_deref(), Some("已核对\n再跟进"));
    assert!(propose(&c, EDIT_JOB, r#"{"job":"乙公司","note":"追加","new_note":"替换"}"#, "x", &today).is_err());
    let (p, _) = write(&c, EDIT_JOB, r#"{"job":"乙公司","new_note":""}"#, "x");
    assert_eq!(field(&p, "备注").after, "（空）");
    assert_eq!(jobs::job(&c, job.id, &today).unwrap().note, None);

    for (kind, module, creator) in [("book", "books", "作者"), ("film", "films", "导演")] {
        let category = kinds::create(&c, module, "编的类型").unwrap();
        let args = json!({"kind":kind,"title":"旧名称","creator":"旧作者","country":"中国"});
        let (_, w) = write(&c, ADD_WORK, &args.to_string(), "x");
        let args = json!({"kind":kind,"title":"旧名称","new_title":"新名称","creator":"新作者","country":"美国","type":"编的类型"});
        let (p, _) = write(&c, EDIT_WORK, &args.to_string(), "x");
        assert_eq!(field(&p, "名称").after, "新名称");
        assert_eq!(field(&p, creator).after, "新作者");
        assert_eq!(field(&p, "国家").after, "美国");
        assert_eq!(field(&p, "类型").after, "编的类型");
        assert_eq!(crate::records::work(&c, crate::records::Kind::parse(kind).unwrap(), w.id).unwrap().kind_id, Some(category.id));
        assert_eq!(p.choices[0].op.target().unwrap().1, w.id);
    }

    let (_, trip) = write(&c, ADD_TRIP, r#"{"name":"甲地","depart_on":"2026-12-01"}"#, "x");
    let (p, _) = write(&c, EDIT_TRIP, r#"{"trip":"甲地","name":"乙地","depart_on":"2026-12-02","add":["雨伞"]}"#, "x");
    assert_eq!(field(&p, "出行").after, "乙地");
    assert_eq!(field(&p, "出发").after, "2026/12/02");
    assert_eq!(field(&p, "加上").after, "雨伞");
    let t = packing::trip(&c, trip.id).unwrap();
    assert_eq!((t.name.as_str(), t.depart_on.as_deref(), t.total), ("乙地", Some("2026-12-02"), 1));
    assert!(serde_json::from_str::<Op>(r#"{"op":"edit_trip","id":1,"add":[],"pack":[]}"#).is_ok());
}

#[test]
fn action_parameters_and_lookup_ranges() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (_, w) = write(&c, ADD_TASK, r#"{"title":"写提纲"}"#, "x");
    let e = propose(&c, EDIT_TASK, r#"{"action":"edit","task":"写提纲","title":"新提纲","parent":"旧任务","unsupported":true}"#, "x", &today).unwrap_err();
    assert!(e.contains("parent") && e.contains("unsupported"), "{e}");
    let (name, args) = crate::youzi::tools::current_call(EDIT_TASK, r#"{"task":"写提纲","title":"新提纲","parent":"","unsupported":null,"replace":"1-1"}"#).unwrap();
    let operation = crate::youzi::tools::write_operation(&name, &args).unwrap();
    assert_eq!(operation, WRITE_TASK);
    let p = propose(&c, operation, &args, "x", &today).unwrap();
    assert_eq!(p.choices[0].op.target(), Some(("task", w.id)));
    assert_eq!(field(&p, "任务").after, "新提纲");
    c.execute("INSERT INTO fin_accounts (name, currency, closed, sort_order) VALUES ('甲银行', 'CNY', 1, 1)", []).unwrap();
    assert!(propose(&c, SET_BALANCE, r#"{"account":"甲银行","amount":1}"#, "x", &today).unwrap_err().contains("未关闭"));
    for i in 0..301 {
        c.execute("INSERT INTO notes (content, created_at, updated_at) VALUES (?1, ?2, ?2)", [format!("编的笔记 {i}"), format!("2026-10-01T00:00:00.{i:03}Z")]).unwrap();
    }
    let n = notes::create(&c, serde_json::from_value(json!({"content":"这里有旧的独特词语"})).unwrap()).unwrap();
    c.execute("UPDATE notes SET created_at = '2020-01-01' WHERE id = ?1", [n.id]).unwrap();
    let p = propose(&c, EDIT_NOTE, r#"{"find":"旧的独特的词语","content":"新内容"}"#, "x", &today).unwrap();
    assert_eq!(p.choices[0].op.target(), Some(("note", n.id)));
}

#[test]
fn write_day_trials_append_and_match() {
    use crate::modules::days as day;
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let tool = days::TOOL;
    let (_,w) = write(&c,tool,r#"{"action":"add","kind":"birthday","name":"小云","date":"--05-01","ideas":"花","remind":[7,0],"gifts":[{"year":"2025","gift":"茶"}]}"#,"x");
    let before = ops::fingerprint(&c,"day",w.id).unwrap();
    let a = json!({"action":"edit","id":w.id,"add_idea":"书","add_gift":{"year":"2026","gift":"杯子"},"pinned":true});
    let p = propose(&c,tool,&a.to_string(),"x",&today).unwrap();
    assert_eq!(field(&p,"礼物").before.as_deref(),Some("2025 茶"));
    assert_eq!(field(&p,"点子").after,"花\n书");
    assert_eq!(before,ops::fingerprint(&c,"day",w.id).unwrap());
    ops::apply(&c,&p.choices[0].op,&today).unwrap();
    assert_eq!(day::get(&c,&today,w.id).unwrap().gifts.len(),2);
    assert_ne!(before,ops::fingerprint(&c,"day",w.id).unwrap());
    write(&c,tool,r#"{"action":"add","name":"小雨","date":"2027-04-10","repeat":"month"}"#,"x");
    assert_eq!(propose(&c,tool,r#"{"action":"edit","find":"小","note":"提醒"}"#,"x",&today).unwrap().choices.len(),2);
    for args in [r#"{"action":"edit","find":"小雨","ideas":"花"}"#,r#"{"action":"edit","find":"小云","bad":1}"#,r#"{"action":"add","id":4,"name":"小风","date":"2027-01-01"}"#] {
        assert!(propose(&c,tool,args,"x",&today).is_err());
    }
    let hidden = Access { hidden: vec!["days".into()], ..Default::default() };
    assert!(definition(tool,&hidden).is_none() && refused(&hidden,tool,"{}").is_some());
}

#[test]
fn write_item_uses_each_modules_fields_and_permissions() {
    use crate::modules::{lists,progress};
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (list,_) = lists::tests::seed(&c);
    let (progress,_,_) = progress::tests::seed(&c);
    let key = format!("list/{list}");
    let tool = made::TOOL;
    let mut access = Access { cloud:true, made:data::made(&c), cloud_allowed:vec![key.clone()], ..Default::default() };
    let args = r#"{"action":"add","module":"游戏","name":"云海","fields":{"平台":"PC","评分":3}}"#;
    assert!(refused(&access,tool,args).is_none());
    assert!(refused(&access,tool,r#"{"module":"动画"}"#).unwrap().text.contains("不发给云端"));
    let prompt = instructions(&c,&access,&today).unwrap();
    assert!(prompt.contains("游戏") && prompt.contains("平台") && !prompt.contains("动画"));
    access.hidden.push(key.clone());
    assert!(refused(&access,tool,args).unwrap().text.contains("隐藏"));
    let (_,w) = write(&c,tool,args,"x");
    let (p,_) = write(&c,tool,&json!({"action":"edit","module":"游戏","id":w.id,"fields":{"评分":5}}).to_string(),"x");
    assert_eq!(answer(tool,Ok(("1-1",1,&p)),false).module,Some(key));
    assert_eq!(field(&p,"字段 · 评分").before.as_deref(),Some("★★★"));
    assert_eq!(lists::item(&c,w.id).unwrap().values.len(),2);
    write(&c,tool,r#"{"action":"add","module":"游戏","name":"云山"}"#,"x");
    assert_eq!(propose(&c,tool,r#"{"action":"edit","module":"游戏","find":"云","fields":{"通关":true}}"#,"x",&today).unwrap().choices.len(),2);
    assert!(propose(&c,tool,r#"{"action":"edit","module":"游戏","find":"云","fields":{"名字":5}}"#,"x",&today).unwrap_err().contains("平台"));
    for bad in [r#""fields":{"平台":"无"}"#,r#""course":"一""#,r#""unknown":"一""#] {
        assert!(propose(&c,tool,&format!(r#"{{"module":"游戏","action":"add","name":"风",{bad}}}"#),"x",&today).is_err());
    }
    let (_,co) = write(&c,tool,r#"{"action":"add","module":"动画","object":"course","name":"第二季"}"#,"x");
    assert_eq!(co.module,format!("progress/{progress}"));
    write(&c,tool,&json!({"action":"edit","module":"动画","object":"course","id":co.id,"note":"测试"}).to_string(),"x");
    let (_,l) = write(&c,tool,r#"{"action":"add","module":"动画","course":"第二季","title":"出发","status":"done","kind":"正篇","finished_month":"2026-11"}"#,"x");
    assert_eq!(l.parent,Some(co.id));
    assert_eq!(propose(&c,tool,r#"{"action":"edit","module":"动画","find":"出发","status":"todo"}"#,"x",&today).unwrap().choices.len(),2);
    let (p,_) = write(&c,tool,&json!({"action":"edit","module":"动画","id":l.id,"status":"doing"}).to_string(),"x");
    assert_eq!(field(&p,"完成月份").before.as_deref(),Some("2026-11"));
    assert!(progress::lesson(&c,l.id).unwrap().finished_month.is_none());
    assert!(ops::fingerprint(&c,"progress_lesson",l.id).is_some());
}

#[test]
fn write_entry_refund_period_and_fixed() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (_,e) = write(&c,ADD_ENTRY,r#"{"amount":22,"currency":"SGD","kind":"餐饮","note":"水果"}"#,"x");
    let (_,r) = write(&c,ADD_ENTRY,r#"{"refund_of":"水果","amount":3}"#,"x");
    assert_eq!(finance::entry(&c,r.id).unwrap().refund_of,Some(e.id));
    assert!(propose(&c,ADD_ENTRY,&json!({"amount":20,"refund_of":e.id}).to_string(),"x",&today).is_err());
    let (_,e) = write(&c,ADD_ENTRY,r#"{"amount":42,"day":"2026-01-01","end_day":"2026-01-05"}"#,"x");
    let (p,_) = write(&c,EDIT_ENTRY,&json!({"id":e.id,"end_day":"2026-01-07"}).to_string(),"x");
    assert!(field(&p,"日期").before.as_ref().unwrap().ends_with("01/05"));
    let (_,f) = write(&c,ADD_ENTRY,r#"{"object":"fixed","name":"订阅","amount":12,"rule":"monthly:2","next_day":"2029-01-02"}"#,"x");
    write(&c,EDIT_ENTRY,&json!({"object":"fixed","id":f.id,"amount":15}).to_string(),"x");
    write(&c,EDIT_ENTRY,r#"{"object":"fixed","find":"订阅","stopped":true}"#,"x");
    let fixed = finance::fixed(&c,f.id).unwrap();
    assert!(fixed.stopped && fixed.amount == 1500);
    assert!(propose(&c,EDIT_ENTRY,r#"{"object":"fixed","find":"订阅","end_day":"2026-12-10"}"#,"x",&today).unwrap_err().contains("end_day"));
}

#[test]
fn write_edits_by_id_and_restore() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (_,j) = write(&c,ADD_JOB,r#"{"company":"蓝天","status":"已投递","day":"2026-01-02"}"#,"x");
    write(&c,EDIT_JOB,&json!({"id":j.id,"status":"面试","day":"2026-01-06"}).to_string(),"x");
    let (p,_) = write(&c,EDIT_JOB,&json!({"id":j.id,"status":"已投递","day":"2026-01-03","link":"https://example.com","follow_up":true}).to_string(),"x");
    assert!(field(&p,"时间线").after.contains("2026-01-03"));
    assert_eq!(jobs::job(&c,j.id,&today).unwrap().followed_on,Some(today.clone()));
    write(&c,EDIT_JOB,&json!({"id":j.id,"status":"面试","undo":true}).to_string(),"x");
    assert_eq!(jobs::job(&c,j.id,&today).unwrap().steps.iter().filter(|s| s.done).count(),1);
    let course = drawing::create_course(&c,serde_json::from_value(json!({"name":"水彩"})).unwrap()).unwrap();
    let l = drawing::create_lesson(&c,course.id,serde_json::from_value(json!({"title":"天空","status":"done"})).unwrap()).unwrap();
    write(&c,FINISH_LESSON,&json!({"id":l.id,"status":"todo","note":"重画"}).to_string(),"x");
    assert!(drawing::lesson(&c,l.id).unwrap().finished_month.is_none());
    let (_,t) = write(&c,ADD_TRIP,r#"{"name":"北城","note":"旧"}"#,"x");
    write(&c,EDIT_TRIP,&json!({"id":t.id,"add":["纸","笔"]}).to_string(),"x");
    write(&c,EDIT_TRIP,&json!({"id":t.id,"pack":["笔"]}).to_string(),"x");
    write(&c,EDIT_TRIP,&json!({"id":t.id,"unpack":["笔"],"note":"新"}).to_string(),"x");
    let trip = packing::trip(&c,t.id).unwrap();
    assert_eq!((trip.total,trip.packed,trip.note.as_deref()),(2,0,Some("新")));
    let (_,n) = write(&c,ADD_NOTE,r#"{"content":"蓝天"}"#,"x");
    write(&c,EDIT_NOTE,&json!({"id":n.id,"pinned":true}).to_string(),"x");
    assert!(notes::get(&c,n.id).unwrap().pinned);
    let (_,a) = write(&c,ADD_ARTICLE,r#"{"content":"蓝天"}"#,"x");
    write(&c,EDIT_ARTICLE,&json!({"id":a.id,"archived":true,"pinned":true}).to_string(),"x");
    articles::trash(&c,a.id).unwrap();
    let (p,_) = write(&c,EDIT_ARTICLE,&json!({"id":a.id,"restore":true}).to_string(),"x");
    assert_eq!(field(&p,"废纸篓").before.as_deref(),Some("是"));
    let article = articles::get(&c,a.id,None).unwrap();
    assert!(article.archived && article.pinned && article.trashed_at.is_none());
}

#[test]
fn bookmark_card_shows_path_and_home_change() {
    use crate::modules::bookmarks as links;
    let c = seeded();
    let ids = links::tests::seed(&c);
    let id = ids["Gmail"];
    let w = ops::rec("bookmarks", "bookmark", id, None, None);
    assert_eq!(w.module,"bookmarks");
    let before = ops::show(&c,&w,"2026-12-01",false).unwrap();
    let print = ops::fingerprint(&c,"bookmark",id).unwrap();
    links::place(&c,&[id],Some(ids["读书"]),None).unwrap();
    links::update(&c,id,serde_json::from_value(json!({"onHome":true})).unwrap()).unwrap();
    let after = ops::show(&c,&w,"2026-12-01",false).unwrap();
    let fields = ops::fields("bookmark",Some(&before),&after);
    assert!(fields.iter().any(|f| f.label == "在" && f.before.as_deref() == Some("工作 / 邮箱") && f.after == "读书"));
    assert!(fields.iter().any(|f| f.label == "首页" && f.after == "是"));
    assert_ne!(print,ops::fingerprint(&c,"bookmark",id).unwrap());
}

/// 游戏, 目标, 分组, 撤完成, 跳过, types and clearing: what 柚子 had not before 2.2.7.
#[test]
fn the_shared_tools_reach_all_of_todo_and_games() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let (p, g) = write(&c, WRITE_TASK, r#"{"object":"goal","action":"add","name":"搬家","group":"生活","due_date":"2027-03-01"}"#, "x");
    assert_eq!((p.label.as_str(), g.kind.as_str(), field(&p, "时间").after.as_str()), ("新目标", "goal", "截止 2027/03/01"));
    let (p, _) = write(&c, WRITE_TASK, r#"{"object":"goal","action":"edit","find":"搬","status":"paused","clear":["due_date"]}"#, "x");
    assert_eq!((field(&p, "状态").after.as_str(), field(&p, "时间").after.as_str()), ("暂停", "（空）"));
    let (p, _) = write(&c, WRITE_TASK, r#"{"object":"group","action":"edit","find":"生活","name":"家里"}"#, "x");
    assert_eq!((p.label.as_str(), field(&p, "名称").after.as_str()), ("改分组", "家里"));
    write(&c, WRITE_TASK, r#"{"object":"group","action":"add","name":"副业"}"#, "x");

    let (_, t) = write(&c, WRITE_TASK, r#"{"action":"add","name":"交房租","note":"转账"}"#, "x");
    write(&c, WRITE_TASK, r#"{"action":"done","find":"交房租"}"#, "x");
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"undone","find":"交房租"}"#, "x");
    assert_eq!((p.label.as_str(), field(&p, "状态").after.as_str()), ("取消完成", "没完成"));
    let (p, _) = write(&c, WRITE_TASK, &json!({"action":"edit","id":t.id,"clear":["note"],"link":"https://example.com"}).to_string(), "x");
    assert_eq!((field(&p, "内容").after.as_str(), field(&p, "链接").after.as_str()), ("（空）", "https://example.com"));
    // an edit and its circle in one call
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"edit","task":"交房租","title":"交十月房租","done":true}"#, "x");
    assert_eq!((field(&p, "任务").after.as_str(), field(&p, "状态").after.as_str()), ("交十月房租", format!("已完成（{}）", today.replace('-', "/")).as_str()));

    write(&c, WRITE_TASK, r#"{"action":"add","name":"浇花","type":"repeat","repeat":"every:3d"}"#, "x");
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"skip","find":"浇花"}"#, "x");
    assert!(p.label == "跳过一次" && field(&p, "时间").before.is_some());
    write(&c, WRITE_TASK, r#"{"action":"add","name":"看论文","type":"progress","target":3,"unit":"篇"}"#, "x");
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"edit","task":"看论文","done":true}"#, "x"); // 「+1」
    assert_eq!(field(&p, "状态").after, "1 / 3篇");
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"add","name":"跑步","type":"checkin","repeat":"daily"}"#, "x");
    assert!(field(&p, "类型").after.starts_with("打卡："));
    let (p, _) = write(&c, WRITE_TASK, r#"{"action":"done","find":"跑步","day":"x"}"#, "昨天跑步打卡了");
    assert!(field(&p, "状态").after.starts_with("打卡 1 天") && !field(&p, "状态").after.contains("今天"));
    // what doesn't belong is said, with what does
    let no = |tool: &str, args: Value| propose(&c, tool, &args.to_string(), "x", &today).unwrap_err();
    assert!(no(WRITE_TASK, json!({"object":"group","action":"edit","find":"副业","due_date":"2027-01-01"})).contains("due_date"));
    assert!(no(WRITE_TASK, json!({"action":"add","name":"x","group":"没有的"})).contains("学业"));
    assert!(no(WRITE_TASK, json!({"action":"done","find":"没有的事"})).contains("请问 Elen"));

    let platform = kinds::list(&c, games::PLATFORMS).unwrap()[0].name.clone();
    let (p, w) = write(&c, WRITE_WORK, &json!({"kind":"game","action":"add","title":"山谷","platform":platform,"status":"doing"}).to_string(), "x");
    assert_eq!((p.module.as_str(), p.label.as_str(), w.kind.as_str(), field(&p, "平台").after.as_str(), field(&p, "状态").after.as_str()), ("games", "新游戏", "game", platform.as_str(), "在玩"));
    let (p, _) = write(&c, WRITE_WORK, r#"{"kind":"游戏","action":"edit","find":"山谷","status":"done","year":"2025","again_add":{"year":"2026","rating":5},"note":"好玩"}"#, "x");
    assert_eq!((p.label.as_str(), field(&p, "二周目起").after.as_str(), field(&p, "备注").after.as_str()), ("改游戏", "2026 年 5 星", "好玩"));
}

/// 「昨天就做完了」: the day it was done goes along, may be put right after, for a task and for each time of a 重复.
#[test]
fn done_days_are_proposed_and_put_right() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let ago = |n: i64| add_days(&today, -n);
    let slash = |d: &str| d.replace('-', "/");
    let state = |p: &Proposal| { let f = field(p, "状态"); (f.before.clone().unwrap_or_default(), f.after.clone()) };
    let on = |n: i64| format!("已完成（{}）", slash(&ago(n)));
    let no = |args: Value, q: &str| propose(&c, WRITE_TASK, &args.to_string(), q, &today).unwrap_err();

    let (_, t) = write(&c, WRITE_TASK, r#"{"action":"add","name":"交房租"}"#, "x");
    // the question's 昨天 wins over the model's arithmetic
    let (p, w) = write(&c, WRITE_TASK, r#"{"action":"done","find":"交房租","day":"2020-01-01"}"#, "房租昨天就交了");
    assert_eq!((p.label.as_str(), w.id, state(&p)), ("完成任务", t.id, ("没完成".into(), on(1))));
    // done already: found by its name, its day moves; done_date there is the day too
    assert_eq!(state(&write(&c, WRITE_TASK, &json!({"action":"done","find":"交房租","day":ago(3)}).to_string(), "x").0), (on(1), on(3)));
    assert_eq!(state(&write(&c, WRITE_TASK, &json!({"action":"done","find":"交房租","done_date":ago(2)}).to_string(), "x").0), (on(3), on(2)));
    assert_eq!(state(&write(&c, WRITE_TASK, &json!({"action":"edit","find":"交房租","done_date":ago(4)}).to_string(), "x").0), (on(2), on(4)));
    assert!(no(json!({"action":"done","find":"交房租","day":ago(4)}), "x").contains("不用改"));
    assert!(no(json!({"action":"done","find":"交房租"}), "x").contains("没找到")); // no day: a done one isn't meant
    assert!(no(json!({"action":"done","id":t.id,"day":ago(-1)}), "x").contains("不能是未来的日子"));
    assert_eq!(state(&write(&c, WRITE_TASK, r#"{"action":"edit","find":"交房租","clear":["done_date"]}"#, "x").0), (on(4), "没完成".into()));
    // the old way of saying it, with the day and with another change
    let (p, _) = write(&c, WRITE_TASK, &json!({"action":"edit","task":"交房租","title":"交十月房租","done":true,"done_date":ago(5)}).to_string(), "x");
    assert_eq!((field(&p, "任务").after.as_str(), state(&p).1), ("交十月房租", on(5)));
    // added as done: the card says so
    let (p, w) = write(&c, WRITE_TASK, r#"{"action":"add","name":"寄快递","done_date":"x"}"#, "昨天寄了快递，记一下");
    assert_eq!((field(&p, "状态").after.as_str(), todo::task(&c, w.id).unwrap().done), (on(1).as_str(), true));

    // 重复: this time, then any time's day by the task's name; what hangs on it shows
    let (_, hair) = write(&c, WRITE_TASK, r#"{"action":"add","name":"理发","type":"repeat","repeat":"after:30d"}"#, "x");
    let next = |n: i64| slash(&ago(n - 30));
    let (p, _) = write(&c, WRITE_TASK, &json!({"action":"done","find":"理发","day":ago(3)}).to_string(), "x");
    assert_eq!(field(&p, "时间").after, format!("下一次 {}", next(3)));
    assert!(no(json!({"action":"edit","id":hair.id,"done_date":ago(3)}), "x").contains("用 done 写 day"));
    let (p, w) = write(&c, WRITE_TASK, r#"{"object":"log","action":"edit","find":"理发","day":"x"}"#, "上次理发其实是昨天");
    assert_eq!((p.label.as_str(), w.kind.as_str(), field(&p, "日期").after.as_str(), field(&p, "下一次").after.as_str()), ("改记录", "log", slash(&ago(1)).as_str(), next(1).as_str()));
    assert_eq!(field(&p, "日期").before.as_deref(), Some(slash(&ago(3)).as_str()));
    assert!(p.choices[0].title.starts_with("理发 "), "{}", p.choices[0].title);
    // several times: which one is asked on the card, the last first
    write(&c, WRITE_TASK, &json!({"action":"done","find":"理发","day":ago(40)}).to_string(), "x");
    let p = propose(&c, WRITE_TASK, &json!({"object":"log","action":"edit","find":"理发","day":ago(2)}).to_string(), "x", &today).unwrap();
    assert_eq!(p.choices.iter().map(|x| x.title.split('：').next().unwrap().to_string()).collect::<Vec<_>>(), [format!("理发 {}", slash(&ago(1))), format!("理发 {}", slash(&ago(40)))]);
    assert!(no(json!({"object":"log","action":"edit","find":"没有的","day":ago(2)}), "x").contains("哪一次"));
    assert!(no(json!({"object":"log","action":"edit","find":"理发"}), "x").contains("day"));
    assert!(no(json!({"object":"log","action":"done","find":"理发"}), "x").contains("只能 edit"));
    // she reads their ids with the task
    let text = crate::youzi::data::record_text(&c, &today, &crate::youzi::data::PageRef { kind: "task".into(), id: hair.id }).unwrap().1;
    assert!(text.contains(&format!("〔log {}〕{}", w.id, ago(1))), "{text}");

    // 进度: full with a record of days ago, then its day moved
    write(&c, WRITE_TASK, r#"{"action":"add","name":"看论文","type":"progress","target":2,"unit":"篇"}"#, "x");
    assert!(no(json!({"action":"edit","find":"看论文","done_date":ago(3)}), "x").contains("用 log"));
    let (p, _) = write(&c, WRITE_TASK, &json!({"action":"log","find":"看论文","amount":2,"day":ago(6)}).to_string(), "x");
    assert_eq!(state(&p).1, format!("已完成（2 / 2，{}）", slash(&ago(6))));
    let (p, _) = write(&c, WRITE_TASK, &json!({"action":"edit","task":"看论文","done":true,"day":ago(5)}).to_string(), "x"); // not +1: it is full
    assert_eq!(state(&p).1, format!("已完成（2 / 2，{}）", slash(&ago(5))));
}

/// A moved record on a confirmed card: opens as its task, and shows as taken back after ⌘Z.
#[test]
fn a_moved_record_is_one_step_and_opens_its_task() {
    let dir = crate::db::tests::temp_dir("act-log");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    st.youzi
        .with_db(|c| c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err))
        .unwrap();
    let today = st.with_db(|c| todo::today(c)).unwrap();
    let task = st
        .with_db(|c| {
            let g = todo::create_group(c, "生活")?.id;
            let t = todo::create_task(c, serde_json::from_value(json!({"groupId": g, "title": "理发", "taskType": "repeat", "repeatRule": "after:30d"})).unwrap())?.id;
            todo::set_done(c, t, true).map(|_| t)
        })
        .unwrap();
    let day = || st.with_db(|c| Ok(todo::logs(c, task)?[0].day.clone())).unwrap();
    let args = json!({"object":"log","action":"edit","find":"理发","day":add_days(&today, -2)}).to_string();
    let p = st.with_db(|c| propose(c, WRITE_TASK, &args, "x", &today)).unwrap();
    st.youzi.with_db(|c| add(c, 1, &p)).unwrap();
    confirm(&st, 1, &[Pick { position: 0, option: None, skip: vec![] }]).unwrap();
    assert_eq!(day(), add_days(&today, -2));
    let written = || {
        let mut card = st.youzi.with_db(|c| card_of(c, 1)).unwrap().unwrap();
        st.with_db(|c| Ok(mark_gone(c, &mut card))).unwrap();
        card.items[0].written.clone().unwrap()
    };
    let w = written();
    assert_eq!((w.kind.as_str(), w.id, w.parent, w.gone), ("task", task, Some(1), false));
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：改记录"));
    assert_eq!((day(), written().gone), (today.clone(), true));
}

#[test]
fn bookmarks_are_added_edited_and_moved() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    let ids = crate::modules::bookmarks::tests::seed(&c);
    let get = |id: i64| crate::modules::bookmarks::get(&c, id).unwrap();
    let (p, w) = write(&c, bookmarks::TOOL, r#"{"action":"add","url":"kernel.org","title":"Kernel","folder":"读","home":true}"#, "x");
    assert_eq!((p.label.as_str(), p.module.as_str(), field(&p, "网址").after.as_str(), field(&p, "在").after.as_str()), ("收网址", "bookmarks", "https://kernel.org", "读书"));
    assert!(get(w.id).on_home && p.note.is_none());
    // the same address again: proposed, and said
    let twin = propose(&c, bookmarks::TOOL, r#"{"action":"add","url":"https://github.com","folder":"读书"}"#, "x", &today).unwrap();
    assert!(twin.note.as_deref().is_some_and(|n| n.contains("GitHub（在 工作）")), "{:?}", twin.note);
    let e = propose(&c, bookmarks::TOOL, r#"{"action":"add","url":"x.com"}"#, "x", &today).unwrap_err();
    assert!(e.contains("缺 folder") && e.contains("工作 / 邮箱"), "{e}");
    let (p, _) = write(&c, bookmarks::TOOL, r#"{"action":"edit","find":"GitHub","folder":"工作 / 邮箱","title":"代码"}"#, "x");
    assert_eq!((field(&p, "名称").after.as_str(), field(&p, "在").after.as_str()), ("代码", "工作 / 邮箱"));
    assert_eq!(get(ids["GitHub"]).parent_id, Some(ids["邮箱"]));
    let (p, _) = write(&c, bookmarks::TOOL, r#"{"object":"folder","action":"edit","find":"邮箱","clear":["folder"]}"#, "x");
    assert_eq!((p.label.as_str(), field(&p, "在").after.as_str()), ("改文件夹", "最外层"));
    let (p, w) = write(&c, bookmarks::TOOL, r#"{"object":"folder","action":"add","title":"工具","folder":"工作"}"#, "x");
    assert_eq!((p.label.as_str(), get(w.id).parent_id), ("新建文件夹", Some(ids["工作"])));
    assert!(propose(&c, bookmarks::TOOL, r#"{"object":"folder","action":"edit","find":"工作","folder":"工具"}"#, "x", &today).unwrap_err().contains("它自己"));
}

/// The same arguments write the same rows whoever sends them (柚子's through a card, Muse's at once).
#[test]
fn a_card_writes_what_the_shared_code_writes() {
    use crate::records::write::{run, Args};
    let rows = |c: &Connection| ["todo_goals", "todo_tasks", "games", "bookmarks"].map(|t| {
        let mut st = c.prepare(&format!("SELECT * FROM {t} ORDER BY id")).unwrap();
        let names: Vec<String> = st.column_names().into_iter().map(String::from).collect();
        let keep: Vec<usize> = (0..names.len()).filter(|i| !names[*i].ends_with("_at")).collect();
        st.query_map([], |r| Ok(keep.iter().map(|i| format!("{:?}", r.get_ref(*i).unwrap())).collect::<Vec<_>>())).unwrap().map(Result::unwrap).collect::<Vec<_>>()
    });
    let (a, b) = (seeded(), seeded());
    let today = todo::today(&a).unwrap();
    for (tool, args) in [
        (WRITE_TASK, json!({"object":"goal","action":"add","name":"搬家","group":"学业"})),
        (WRITE_TASK, json!({"object":"task","action":"add","name":"订车","goal":"搬家","due_date":"2027-02-20","note":"周末"})),
        (WRITE_TASK, json!({"object":"task","action":"edit","id":1,"clear":["note"],"link":"https://example.com"})),
        (WRITE_WORK, json!({"kind":"game","action":"add","title":"山谷","status":"done","year":"2025"})),
        (bookmarks::TOOL, json!({"object":"folder","action":"add","title":"工具"})),
        (bookmarks::TOOL, json!({"object":"link","action":"add","url":"kernel.org","folder":"工具"})),
    ] {
        write(&a, tool, &args.to_string(), "x");
        run(&b, tool, &Args::parse(&args.to_string()).unwrap(), &today).unwrap_or_else(|_| panic!("{args}"));
    }
    assert_eq!(rows(&a), rows(&b));
}

/// Cards from before 2.2.7 keep their operations: read under today's tool, labelled and confirmed as they were.
#[test]
fn older_task_and_work_cards_still_confirm() {
    let c = seeded();
    let today = todo::today(&c).unwrap();
    for (tool, op, label) in [
        (ADD_TASK, r#"{"op":"add_task","patch":{"title":"交房租","groupId":1}}"#, "新任务"),
        (EDIT_TASK, r#"{"op":"edit_task","id":1,"patch":null,"done":true,"log":null}"#, "改任务"),
        (ADD_WORK, r#"{"op":"add_work","module":"books","patch":{"title":"三体"}}"#, "新书"),
        (EDIT_WORK, r#"{"op":"edit_work","module":"books","id":1,"patch":{"rating":5}}"#, "改书"),
    ] {
        let op: Op = serde_json::from_str(op).unwrap();
        let w = ops::apply(&c, &op, &today).unwrap();
        assert_eq!(label_of(crate::youzi::tools::card_name(tool), &w.module, Some(&op)), label);
    }
    assert!(todo::task(&c, 1).unwrap().done);
    assert_eq!(books::get(&c, 1).unwrap().rating, Some(5));
}

#[test]
fn cards_say_what_they_touch() {
    use crate::youzi::tools::missing;
    let c = seeded();
    let today = todo::today(&c).unwrap();
    // a past next day books what is due: on the card
    let p = propose(&c, ADD_ENTRY, r#"{"object":"fixed","name":"房租","amount":100,"rule":"monthly:1","next_day":"2026-01-01"}"#, "x", &today).unwrap();
    assert!(field(&p, "已入账").after.contains("笔，到"));
    // taking a passage out is a change
    assert!(missing("pomelo_write_note", r#"{"action":"edit","id":1,"old":"一段","new":""}"#, true).is_none());
    assert!(missing("pomelo_write_article", r#"{"action":"edit","id":1,"old":"一段","new":""}"#, true).is_none());
    assert!(missing("pomelo_write_note", r#"{"action":"edit","id":1,"new":""}"#, true).is_some());
    // only an edit takes a step back or follows up
    assert!(propose(&c, ADD_JOB, r#"{"company":"甲","status":"已投递","undo":true}"#, "x", &today).is_err());
}
