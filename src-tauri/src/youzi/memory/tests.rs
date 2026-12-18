use super::*;
use crate::youzi::store::tests::memory_db;

fn gid(c: &Connection, name: &str) -> i64 {
    group_named(c, name).unwrap()
}

fn hist(c: &Connection, id: i64) -> Vec<(String, Option<String>, Option<String>, String)> {
    history(c, id).unwrap().into_iter().rev().map(|h| (h.action, h.before, h.after, h.by)).collect()
}

#[test]
fn six_groups_to_start() {
    let c = memory_db();
    assert_eq!(groups(&c).unwrap().iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["关于我", "正在进行", "偏好和口味", "相处方式", "人和关系", "定下的事"]);
    assert!(list(&c).unwrap().is_empty());
    assert!(section(&c).unwrap().ends_with("记忆本还是空的。"));
}

#[test]
fn the_rules_turn_down() {
    // length
    assert!(check("", true).is_err());
    assert!(check(&"字".repeat(MAX_CHARS + 1), false).is_err());
    assert_eq!(check(&format!("- {}", "字".repeat(MAX_CHARS)), true).unwrap().chars().count(), MAX_CHARS);
    // relative time: 柚子 only (I may write what I like)
    for t in ["下周三去成都", "最近在学吉他", "今年想考雅思"] {
        assert!(check(t, true).unwrap_err().contains("具体的日期"), "{t}");
        assert!(check(t, false).is_ok());
    }
    assert!(check("2026-12-09 去成都", true).is_ok());
    // secrets: never, not even mine
    for t in ["身份证 110101199001011234", "银行卡 6222 0202 0000 1234 567", "邮箱密码是 abc12345", "验证码 382910", "WiFi 口令 pomelo2026"] {
        assert!(check(t, false).unwrap_err().contains("永远不记"), "{t}");
    }
    assert!(check("密码学是喜欢的课", false).is_ok());
    assert!(check("手机尾号 1234", false).is_ok());
}

/// 2.0 review: the code right after its word, not a word and a number anywhere; the words for time that goes stale that
/// were missing, and the habits and dates that aren't.
#[test]
fn secrets_need_the_code_by_the_word_and_more_time_words_go_stale() {
    for t in ["密码学课 2026 年开", "在学密码学，教材是 2nd 版", "验证码一般发到 iPhone 15 上", "护照照片 2026 年换", "银行卡丢了，2026-03 补办", "用 1Password 管密码", "pin 码改过，4 位"] {
        assert!(check(t, false).is_ok(), "{t}");
    }
    for t in ["WiFi 密码：pomelo2026", "密码改成了 abcd1234", "password: hunter22", "门禁 pin 码 4821", "身份证号码 11010119900101", "护照号 E12345678", "卡号是 622202020000"] {
        assert!(check(t, false).unwrap_err().contains("永远不记"), "{t}");
    }
    for t in ["今晚去吃火锅", "明早 8 点的车", "前年去过京都", "后年想换工作", "这两天在搬家", "前阵子换了工作", "下下周要交论文", "这周末去爬山", "今年年底考雅思"] {
        assert!(check(t, true).unwrap_err().contains("具体的日期"), "{t}");
    }
    for t in ["每个周末去爬山", "每个月底交房租", "2026 年底考雅思", "以前年轻时学过钢琴", "以后年纪大了想住海边", "下次见面带书"] {
        assert!(check(t, true).is_ok(), "{t}");
    }
}

#[test]
fn add_edit_merge_move_delete_keep_their_history() {
    let c = memory_db();
    let me = gid(&c, "关于我");
    let taste = gid(&c, "偏好和口味");
    let a = add(&c, me, "叫我小柚", "pinned", By::youzi(Some(3))).unwrap();
    // the same text (letters and digits only, any case) is turned down
    assert!(add(&c, taste, "叫我 小柚！", "pinned", By::me()).unwrap_err().contains(&format!("编号 {a}")));
    // only groups that exist
    assert!(add(&c, 999, "对芒果过敏", "pinned", By::me()).is_err());
    assert!(group_named(&c, "健康").unwrap_err().contains("关于我、正在进行"));

    let b = add(&c, taste, "不吃香菜", "pinned", By::youzi(Some(5))).unwrap();
    let d = add(&c, taste, "不吃葱", "pinned", By::me()).unwrap();
    // edit: text and group, the old text kept in its history
    let m = edit(&c, b, Some("不吃香菜和芹菜"), None, By::youzi(Some(9))).unwrap();
    assert_eq!((m.content.as_str(), m.group.as_str()), ("不吃香菜和芹菜", "偏好和口味"));
    assert!(edit(&c, b, Some("叫我小柚"), None, By::me()).unwrap_err().contains("pomelo_memory（action=merge）"));
    assert!(edit(&c, b, Some("下周不吃香菜"), None, By::youzi(None)).is_err());
    // merge: into the first, the others gone (their history stays)
    let merged = merge(&c, &[b, d, b], "不吃香菜、芹菜和葱", None, By::youzi(Some(11))).unwrap();
    assert_eq!(merged.id, b);
    assert!(merge(&c, &[a], "x", None, By::me()).is_err());
    assert!(get(&c, d).is_err());
    assert_eq!(hist(&c, d).last().unwrap().0, "merge");
    // move and delete
    assert_eq!(set_layer(&c, b, "archive", By::me()).unwrap().layer, "archive");
    assert!(set_layer(&c, b, "attic", By::me()).is_err());
    assert_eq!(pinned(&c).unwrap().len(), 1);
    assert!(!section(&c).unwrap().contains("香菜"));
    delete(&c, a, By::me()).unwrap();
    assert!(list(&c).unwrap().iter().all(|m| m.id != a));

    assert_eq!(
        hist(&c, b),
        [
            ("add".into(), None, Some("不吃香菜".into()), "youzi".into()),
            ("edit".into(), Some("不吃香菜".into()), Some("不吃香菜和芹菜".into()), "youzi".into()),
            ("merge".into(), Some("「不吃香菜和芹菜」 + 「不吃葱」".into()), Some("不吃香菜、芹菜和葱".into()), "youzi".into()),
            ("archive".into(), None, Some("不吃香菜、芹菜和葱".into()), "me".into()),
        ]
    );
    assert_eq!(history(&c, b).unwrap().iter().filter_map(|h| h.message_id).collect::<Vec<_>>(), [11, 9, 5]);
    assert_eq!(hist(&c, a).last().unwrap().0, "delete");
    // moving groups is logged too
    let n = add(&c, me, "在新加坡工作", "pinned", By::me()).unwrap();
    edit(&c, n, None, Some(gid(&c, "正在进行")), By::me()).unwrap();
    assert_eq!(hist(&c, n)[1], ("group".into(), Some("关于我".into()), Some("正在进行".into()), "me".into()));
}

#[test]
fn groups_are_mine() {
    let c = memory_db();
    let g = group_add(&c, "雅思").unwrap();
    assert!(group_add(&c, " 雅思 ").is_err());
    assert!(group_add(&c, &"长".repeat(13)).is_err());
    group_rename(&c, g, "考试").unwrap();
    assert!(group_rename(&c, g, "关于我").is_err());
    let id = add(&c, g, "雅思口语目标 7 分", "pinned", By::me()).unwrap();
    assert!(group_delete(&c, g).unwrap_err().contains("还有记忆"));
    delete(&c, id, By::me()).unwrap();
    group_delete(&c, g).unwrap();
    let all: Vec<i64> = groups(&c).unwrap().iter().map(|g| g.id).collect();
    group_order(&c, &all.iter().rev().copied().collect::<Vec<_>>()).unwrap();
    assert_eq!(groups(&c).unwrap()[0].name, "定下的事");
    for id in &all[1..] {
        group_delete(&c, *id).unwrap();
    }
    assert!(group_delete(&c, all[0]).unwrap_err().contains("至少"));
}

#[test]
fn section_and_markdown() {
    let c = memory_db();
    let a = add(&c, gid(&c, "关于我"), "叫我小柚", "pinned", By::me()).unwrap();
    let b = add(&c, gid(&c, "定下的事"), "每周日晚上一起回顾一周", "pinned", By::me()).unwrap();
    let z = add(&c, gid(&c, "关于我"), "2026-03 搬到新加坡", "archive", By::me()).unwrap();
    let s = section(&c).unwrap();
    assert!(s.contains(&format!("### 关于我\n- [{a}] 叫我小柚\n### 定下的事\n- [{b}] 每周日晚上一起回顾一周")));
    assert!(!s.contains("新加坡"));
    let md = markdown(&c).unwrap();
    assert!(md.starts_with("# 柚子的记忆本\n\n## 关于我\n\n### 常驻\n\n- 叫我小柚（"));
    assert!(md.contains("### 档案\n\n- 2026-03 搬到新加坡（"));
    assert!(!md.contains("## 正在进行"));
    let found = archive_block(&[used(&get(&c, z).unwrap())]);
    assert!(found.starts_with(ARCHIVE_HEAD) && found.contains(&format!("[{z}] 2026-03 搬到新加坡")));
    assert_eq!(archive_block(&[]), "");
}

#[test]
fn a_tidy_applies_what_it_may_and_archives_the_stale() {
    let c = memory_db();
    let me = gid(&c, "关于我");
    let a = add(&c, me, "叫我小柚", "pinned", By::me()).unwrap();
    let b = add(&c, me, "大家叫小柚", "pinned", By::me()).unwrap();
    let old = add(&c, gid(&c, "正在进行"), "在准备 2026-06 的雅思", "pinned", By::me()).unwrap();
    let used = add(&c, gid(&c, "正在进行"), "在写毕业论文", "pinned", By::me()).unwrap();
    c.execute("UPDATE memos SET created_at = '2026-01-01T00:00:00Z', updated_at = '2026-01-01T00:00:00Z'", []).unwrap();
    // nothing is stale while 用到 isn't being recorded at all
    assert!(stale(&c, "2026-12-01").unwrap().is_empty());
    c.execute("INSERT INTO memo_uses (memo_id, last_used, uses) VALUES (?1, '2026-11-30', 3)", [used]).unwrap();
    assert_eq!(stale(&c, "2026-12-01").unwrap(), [a, b, old]);
    c.execute("INSERT INTO memo_uses (memo_id, last_used, uses) VALUES (?1, '2026-11-20', 1), (?2, '2026-11-20', 1)", [a, b]).unwrap();
    assert_eq!(stale(&c, "2026-12-01").unwrap(), [old]);
    assert!(tidy_material(&c, "2026-12-01").unwrap().contains(&format!("[{old}] 正在进行｜在准备 2026-06 的雅思｜记于 2026-01-01 · 60 天没用到")));

    let reply = format!(
        "好的：{{\"ops\": [{{\"op\": \"merge\", \"ids\": [{a}, {b}], \"content\": \"叫我小柚\"}}, {{\"op\": \"edit\", \"id\": {used}, \"content\": \"下周交毕业论文\"}}, {{\"op\": \"archive\", \"id\": 999}}, {{\"op\": \"shred\", \"id\": {a}}}]}}"
    );
    let t = apply_tidy(&c, "asked", &reply, "2026-12-01").unwrap();
    assert_eq!(t.changes, ["合并成：叫我小柚", "挪到档案（60 天没用到）：在准备 2026-06 的雅思"]);
    assert_eq!(t.skipped.len(), 3);
    assert_eq!(get(&c, old).unwrap().layer, "archive");
    let h = history(&c, a).unwrap();
    assert_eq!((h[0].by.as_str(), h[0].tidy_id.is_some()), ("tidy", true));
    assert!(tidy_line(&t).starts_with("整理了一遍记忆本，改了 2 处：\n\n- 合并成：叫我小柚"));
    assert_eq!(tidy_line(&Tidied::default()), "整理了一遍记忆本，没有要改的。");
    assert!(apply_tidy(&c, "asked", r#"{"ops":[]}"#, "2026-12-01").unwrap().changes.is_empty());
}

#[test]
fn when_a_tidy_is_needed() {
    let c = memory_db();
    assert_eq!(tidy_needed(&c).unwrap(), None);
    store::pref_set(&c, TIDY_PREF, &true).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), Some("asked"));
    store::pref_set(&c, TIDY_PREF, &false).unwrap();
    let g = gid(&c, "关于我");
    for i in 0..=PINNED_MAX {
        add(&c, g, &format!("第 {i} 条"), "pinned", By::me()).unwrap();
    }
    assert_eq!(tidy_needed(&c).unwrap(), Some("full"));
    store::pref_set(&c, TIDY_PREF, &true).unwrap();
    for bad in ["普通文字", "{}", r#"{"ops":null}"#, r#"{"ops":{}}"#, r#"{"ops":[{}]}"#] {
        assert!(apply_tidy(&c, "asked", bad, &today(&c).unwrap()).is_err(), "{bad}");
        assert_eq!(tidy_needed(&c).unwrap(), Some("asked"));
        assert_eq!(pinned(&c).unwrap().len(), PINNED_MAX + 1);
        assert_eq!(c.query_row("SELECT count(*) FROM memo_tidies", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    store::pref_set(&c, TIDY_PREF, &false).unwrap();
    // a 整理 brings 常驻 down to PINNED_MAX even when the model moved nothing (2.0 review)
    let t = apply_tidy(&c, "full", r#"{"ops":[]}"#, &today(&c).unwrap()).unwrap();
    assert_eq!(pinned(&c).unwrap().len(), PINNED_MAX);
    assert_eq!(t.changes, ["挪到档案（常驻满了，最久没用到）：第 0 条"]);
    // over again the same day: not until tomorrow
    add(&c, g, "又一条", "pinned", By::me()).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), None);
    c.execute("UPDATE memo_tidies SET created_at = '2020-01-01T00:00:00Z'", []).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), Some("full"));
}

/// 2.0 review: over PINNED_MAX after the model's ops, the longest unused (用到, else last changed) go to the archive, in
/// the same step and the same changes; a full book's 整理 that changed nothing says nothing in the main conversation.
#[test]
fn a_tidy_that_keeps_failing_gives_up_for_the_day() {
    let c = memory_db();
    let g = gid(&c, "关于我");
    for i in 0..=PINNED_MAX { add(&c, g, &format!("第 {i} 条"), "pinned", By::me()).unwrap(); }
    store::pref_set(&c, TIDY_PREF, &true).unwrap();
    let bad = Err("整理结果没有 JSON".to_string());
    assert_eq!((tidy_tried(&c, &bad).unwrap(), tidy_tried(&c, &bad).unwrap(), tidy_needed(&c).unwrap()), (None, None, Some("asked")));
    assert_eq!(tidy_tried(&c, &bad).unwrap().as_deref(), Some("整理结果没有 JSON"));
    assert_eq!(tidy_needed(&c).unwrap(), None);
    // asked again: three more tries; a good one clears the count
    store::pref_set(&c, TIDY_PREF, &true).unwrap();
    assert_eq!((tidy_needed(&c).unwrap(), tidy_tried(&c, &bad).unwrap()), (Some("asked"), None));
    assert_eq!(tidy_tried(&c, &Ok(())).unwrap(), None);
    store::pref_set(&c, TIDY_PREF, &false).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), Some("full"));
}

#[test]
fn a_tidy_keeps_the_pinned_layer_within_its_size() {
    let c = memory_db();
    let g = gid(&c, "关于我");
    let ids: Vec<i64> = (0..PINNED_MAX + 2).map(|i| add(&c, g, &format!("第 {i} 条"), "pinned", By::me()).unwrap()).collect();
    c.execute("UPDATE memos SET updated_at = '2026-11-01T08:00:00.000Z'", []).unwrap();
    c.execute("INSERT INTO memo_uses (memo_id, last_used, uses) VALUES (?1, '2026-12-01', 4), (?2, '2026-10-01', 1)", [ids[0], ids[10]]).unwrap();
    // the model merges two: one over still, so the longest unused goes (the one used in October, before the rest's November)
    let reply = format!("{{\"ops\": [{{\"op\": \"merge\", \"ids\": [{}, {}], \"content\": \"第 1 条和第 2 条\"}}]}}", ids[1], ids[2]);
    let t = apply_tidy(&c, "full", &reply, "2026-12-02").unwrap();
    assert_eq!(t.changes, ["合并成：第 1 条和第 2 条", "挪到档案（常驻满了，最久没用到）：第 10 条"]);
    assert_eq!(pinned(&c).unwrap().len(), PINNED_MAX);
    assert_eq!(get(&c, ids[10]).unwrap().layer, "archive");
    assert_eq!(get(&c, ids[0]).unwrap().layer, "pinned");
    // the next ones by when they last changed, then by number
    for i in 0..3 {
        add(&c, g, &format!("新的 {i}"), "pinned", By::me()).unwrap();
    }
    let t = apply_tidy(&c, "full", r#"{"ops":[]}"#, "2026-12-02").unwrap();
    assert_eq!(t.changes, ["挪到档案（常驻满了，最久没用到）：第 3 条", "挪到档案（常驻满了，最久没用到）：第 4 条", "挪到档案（常驻满了，最久没用到）：第 5 条"]);
    // undone in one step with the rest of the 整理 (the caller's with_youzi_undo): one tidy, its history rows
    let tidy: i64 = c.query_row("SELECT max(id) FROM memo_tidies", [], |r| r.get(0)).unwrap();
    let rows: i64 = c.query_row("SELECT count(*) FROM memo_history WHERE tidy_id = ?1 AND action = 'archive'", [tidy], |r| r.get(0)).unwrap();
    assert_eq!(rows, 3);
    // its line: always when asked; when full only if something changed
    assert!(says("asked", &Tidied::default()));
    assert!(!says("full", &Tidied::default()));
    assert!(says("full", &t));
}

#[test]
fn the_mock_tidy_merges_two_of_a_group() {
    let c = memory_db();
    let g = gid(&c, "偏好和口味");
    let a = add(&c, g, "不吃香菜", "pinned", By::me()).unwrap();
    let b = add(&c, g, "不吃葱", "pinned", By::me()).unwrap();
    let reply = mock_tidy(&tidy_material(&c, "2026-12-01").unwrap());
    let t = apply_tidy(&c, "asked", &reply, "2026-12-01").unwrap();
    assert_eq!(t.changes, ["合并成：不吃香菜；不吃葱"]);
    assert!(get(&c, b).is_err() && get(&c, a).is_ok());
}

#[test]
fn the_mock_model_remembers_and_forgets() {
    let offered = [TOOL];
    assert_eq!(mock_calls("/记住 不吃香菜", "", &offered), [(TOOL, json!({ "action": ADD, "group": "偏好和口味", "content": "不吃香菜" }))]);
    assert_eq!(mock_calls("叫我小柚。", "", &offered), [(TOOL, json!({ "action": ADD, "group": "关于我", "content": "叫我小柚" }))]);
    assert_eq!(mock_calls("忘掉香菜", "### 偏好和口味\n- [12] 不吃香菜", &offered), [(TOOL, json!({ "action": DELETE, "id": 12 }))]);
    assert_eq!(mock_calls("整理一下记忆", "", &offered), [(TOOL, json!({ "action": TIDY }))]);
    // not offered (a 子对话, a schedule): nothing
    assert!(mock_calls("/记住 不吃香菜", "", &[]).is_empty());
    assert!(mock_calls("今天吃什么", "", &offered).is_empty());
}

#[test]
fn the_tools_are_defined_with_the_groups() {
    let names = vec!["关于我".to_string(), "雅思".into()];
    let d = definition(&names);
    assert_eq!(d["function"]["name"], TOOL);
    assert_eq!(d["function"]["parameters"]["properties"]["action"]["enum"], json!(ACTIONS));
    assert_eq!(d["function"]["parameters"]["properties"]["group"]["enum"], json!(["关于我", "雅思"]));
    assert_eq!(d["function"]["parameters"]["required"], json!(["action"]));
}

/// pomelo_memory's actions that change the book, each one undoable step (what run_tool does without the vector service
/// and the window); find by words; an action it doesn't have.
#[test]
fn every_action_of_the_tool_does_its_part() {
    let dir = crate::db::tests::temp_dir("memory-actions");
    let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    let run = |a: Value| apply(&st, &a, 7);
    let made = run(json!({ "action": ADD, "group": "偏好和口味", "content": "不吃香菜" }));
    assert_eq!(made.state, crate::youzi::own::DONE, "{}", made.text);
    let a = made.records[0].id;
    let b = run(json!({ "action": ADD, "group": "偏好和口味", "content": "不吃葱" })).records[0].id;
    assert_eq!(run(json!({ "action": EDIT, "id": a, "content": "不吃香菜和芹菜" })).label, "改了：不吃香菜和芹菜");
    assert_eq!(run(json!({ "action": MERGE, "ids": [a, b], "content": "不吃香菜、芹菜和葱" })).records[0].id, a);
    assert_eq!(run(json!({ "action": MOVE, "id": a, "layer": "archive" })).label, "挪到档案：不吃香菜、芹菜和葱");
    let found = found_answer(&by_words(&st, "香菜"));
    assert!(found.text.contains("不吃香菜、芹菜和葱"), "{}", found.text);
    assert_eq!(run(json!({ "action": DELETE, "id": a })).label, "忘掉了：不吃香菜、芹菜和葱");
    assert!(st.youzi.with_db(|c| list(c)).unwrap().is_empty());
    // each change one step: undone, the memo is back
    assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：删掉记忆"));
    assert_eq!(st.youzi.with_db(|c| list(c)).unwrap().len(), 1);
    let wrong = run(json!({ "action": "burn" }));
    assert!(wrong.state == "failed" && wrong.text.contains("add / edit"), "{}", wrong.text);
    // a call under an old name runs as its action (tools::current_call)
    let (name, args) = crate::youzi::tools::current_call("memory_add", r#"{"group":"关于我","content":"叫我小柚"}"#).unwrap();
    assert_eq!(name, TOOL);
    assert_eq!(run(serde_json::from_str(&args).unwrap()).label, "记下了：叫我小柚");
}

#[test]
fn import_replaces_the_book() {
    let c = memory_db();
    let a = add(&c, gid(&c, "关于我"), "叫我小柚", "pinned", By::me()).unwrap();
    record_uses(&c, &[a]).unwrap();
    replace_book(&c, &[("雅思".into(), vec![("口语目标 7 分".into(), "archive".into(), "2026-01-02T00:00:00Z".into(), "2026-02-03T00:00:00Z".into())]), ("关于我".into(), vec![])]).unwrap();
    let m = &list(&c).unwrap()[0];
    assert_eq!((m.group.as_str(), m.content.as_str(), m.layer.as_str(), m.created_at.as_str(), m.last_used.as_deref()), ("雅思", "口语目标 7 分", "archive", "2026-01-02T00:00:00Z", None));
    assert_eq!(groups(&c).unwrap().len(), 2);
    assert!(history(&c, a).unwrap().is_empty());
    assert!(replace_book(&c, &[]).is_err());
}
