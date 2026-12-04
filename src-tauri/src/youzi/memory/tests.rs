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
    assert!(edit(&c, b, Some("叫我小柚"), None, By::me()).unwrap_err().contains("memory_merge"));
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
    assert!(apply_tidy(&c, "asked", "没什么要改的", "2026-12-01").unwrap().changes.is_empty());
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
    // a 整理 today that kept them all: not again until tomorrow
    apply_tidy(&c, "full", "{}", &today(&c).unwrap()).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), None);
    c.execute("UPDATE memo_tidies SET created_at = '2020-01-01T00:00:00Z'", []).unwrap();
    assert_eq!(tidy_needed(&c).unwrap(), Some("full"));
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
    let offered = [ADD, EDIT, DELETE, TIDY];
    assert_eq!(mock_calls("/记住 不吃香菜", "", &offered), [(ADD, json!({ "group": "偏好和口味", "content": "不吃香菜" }))]);
    assert_eq!(mock_calls("叫我小柚。", "", &offered), [(ADD, json!({ "group": "关于我", "content": "叫我小柚" }))]);
    assert_eq!(mock_calls("忘掉香菜", "### 偏好和口味\n- [12] 不吃香菜", &offered), [(DELETE, json!({ "id": 12 }))]);
    assert_eq!(mock_calls("整理一下记忆", "", &offered), [(TIDY, json!({}))]);
    // not offered (a 子对话, a schedule): nothing
    assert!(mock_calls("/记住 不吃香菜", "", &[]).is_empty());
    assert!(mock_calls("今天吃什么", "", &offered).is_empty());
}

#[test]
fn the_tools_are_defined_with_the_groups() {
    let names = vec!["关于我".to_string(), "雅思".into()];
    for t in [ADD, EDIT, MERGE, MOVE, DELETE, FIND, TIDY] {
        let d = definition(t, &names).unwrap();
        assert_eq!(d["function"]["name"], t);
    }
    assert_eq!(definition(ADD, &names).unwrap()["function"]["parameters"]["properties"]["group"]["enum"], json!(["关于我", "雅思"]));
    assert!(definition("memory_burn", &names).is_none());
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
