use super::*;
use crate::db::tests::memory_db;
use serde_json::json;

fn tp(v: serde_json::Value) -> TaskPatch {
    serde_json::from_value(v).unwrap()
}

#[test]
fn tasks_made_from_notes() {
    use crate::modules::notes;
    let c = memory_db();
    let g = create_group(&c, "生活").unwrap().id;
    let n = notes::create(&c, serde_json::from_value(json!({ "content": "周末\n- 交水电费\n- 给房东打电话" })).unwrap()).unwrap().id;
    let t = create_task(&c, tp(json!({ "groupId": g, "title": "周末", "note": "全文", "fromNote": n }))).unwrap();
    assert_eq!(t.from_note, Some(n));
    create_task(&c, tp(json!({ "groupId": g, "title": "给房东打电话", "fromNote": n }))).unwrap();
    let titles: Vec<String> = notes::get(&c, n).unwrap().tasks.into_iter().map(|x| x.title).collect();
    assert_eq!(titles, ["周末", "给房东打电话"]);
    assert!(create_task(&c, tp(json!({ "groupId": g, "title": "x", "fromNote": 999 }))).unwrap_err().contains("笔记"));
    // a notes import keeps the link (same createdAt); deleting the note leaves the task unlinked
    let rec = notes::export(&c).unwrap();
    notes::replace_all(&c, &rec).unwrap();
    let n2 = notes::list(&c, &notes::Filter::default()).unwrap()[0].id;
    assert_eq!(task(&c, t.id).unwrap().from_note, Some(n2));
    notes::delete(&c, n2).unwrap();
    assert_eq!(task(&c, t.id).unwrap().from_note, None);
}
fn gp(v: serde_json::Value) -> GoalPatch {
    serde_json::from_value(v).unwrap()
}
fn done_ids(c: &Connection) -> Vec<i64> {
    let mut st = c.prepare("SELECT id FROM todo_tasks WHERE done = 1 ORDER BY id").unwrap();
    st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}
fn titles(ts: &[PlacedTask]) -> Vec<&str> {
    ts.iter().map(|p| p.task.title.as_str()).collect()
}

#[test]
fn groups_unique_and_cascade() {
    let c = memory_db();
    let a = create_group(&c, " 🖥️ Diploma ").unwrap();
    assert_eq!((a.name.as_str(), a.sort_order, a.open), ("🖥️ Diploma", 1, 0));
    assert!(create_group(&c, "🖥️ Diploma").unwrap_err().contains("已经有"));
    assert!(create_group(&c, " ").is_err());
    let b = create_group(&c, "📌 Pick Up").unwrap();
    assert_eq!(b.sort_order, 2);
    assert_eq!(rename_group(&c, b.id, "📌 Later").unwrap().name, "📌 Later");
    let g = create_goal(&c, gp(json!({"groupId": a.id, "name": "毕业"}))).unwrap();
    create_task(&c, tp(json!({"goalId": g.id, "title": "x"}))).unwrap();
    create_task(&c, tp(json!({"groupId": a.id, "title": "y"}))).unwrap();
    assert_eq!(group(&c, a.id).unwrap().open, 2);
    delete_group(&c, a.id).unwrap();
    assert_eq!(count(&c).unwrap(), 1); // only 📌 Later left
    assert!(delete_group(&c, a.id).is_err());
}

#[test]
fn goals_progress_counts_leaves_and_move_group() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let b = create_group(&c, "B").unwrap().id;
    assert!(create_goal(&c, gp(json!({"name": "x"}))).is_err());
    assert!(create_goal(&c, gp(json!({"groupId": a, "name": "x", "startDate": "2026-10-02", "endDate": "2026-10-01"}))).is_err());
    let g = create_goal(&c, gp(json!({"groupId": a, "name": "Personal Website", "startDate": "2026-10-01"}))).unwrap();
    assert_eq!((g.status, g.total, g.sort_order), (GoalStatus::Active, 0, 1));
    let t1 = create_task(&c, tp(json!({"goalId": g.id, "title": "选框架"}))).unwrap();
    let t2 = create_task(&c, tp(json!({"goalId": g.id, "title": "写页面"}))).unwrap();
    create_task(&c, tp(json!({"parentId": t2.id, "title": "首页"}))).unwrap();
    create_task(&c, tp(json!({"parentId": t2.id, "title": "关于"}))).unwrap();
    set_done(&c, t1.id, true).unwrap();
    let g = goal(&c, g.id).unwrap();
    assert_eq!((g.total, g.done), (3, 1)); // 写页面 has children → not a leaf

    let g = update_goal(&c, g.id, gp(json!({"groupId": b, "status": "paused", "review": " 慢慢来 "}))).unwrap();
    assert_eq!((g.group_id, g.status, g.review.as_deref()), (b, GoalStatus::Paused, Some("慢慢来")));
    assert!(tasks(&c, None, Some(g.id)).unwrap().iter().all(|t| t.group_id == b));
    delete_goal(&c, g.id).unwrap();
    assert_eq!(count(&c).unwrap(), 2); // groups only
}

#[test]
fn tasks_place_order_and_validate() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let g = create_goal(&c, gp(json!({"groupId": a, "name": "G"}))).unwrap().id;
    let r1 = create_task(&c, tp(json!({"groupId": a, "title": " 嘉信入金 "}))).unwrap();
    let r2 = create_task(&c, tp(json!({"groupId": a, "title": "b"}))).unwrap();
    let s = create_task(&c, tp(json!({"parentId": r1.id, "groupId": 999, "title": "sub"}))).unwrap();
    let in_goal = create_task(&c, tp(json!({"goalId": g, "title": "g1"}))).unwrap();
    assert_eq!((r1.title.as_str(), r1.sort_order, r2.sort_order), ("嘉信入金", 1, 2));
    assert_eq!((s.group_id, s.goal_id, s.parent_id, s.sort_order), (a, None, Some(r1.id), 1));
    assert_eq!((in_goal.group_id, in_goal.goal_id, in_goal.sort_order), (a, Some(g), 1));
    assert_eq!(tasks(&c, Some(a), None).unwrap().len(), 3); // loose only
    assert_eq!(tasks(&c, None, Some(g)).unwrap().len(), 1);

    for bad in [
        json!({"groupId": a}),
        json!({"title": "no place"}),
        json!({"groupId": a, "title": "x", "startDate": "2026-01-22"}),
        json!({"groupId": a, "title": "x", "startDate": "2026-01-25", "dueDate": "2026-01-22"}),
        json!({"groupId": a, "title": "x", "planDate": "2026-02-30"}),
    ] {
        assert!(create_task(&c, tp(bad.clone())).is_err(), "{bad}");
    }
    let u = update_task(&c, r2.id, tp(json!({"startDate": "2027-01-22", "dueDate": "2027-01-25", "link": " https://canvas ", "collapsed": true}))).unwrap();
    assert_eq!((u.start_date.as_deref(), u.link.as_deref(), u.collapsed), (Some("2027-01-22"), Some("https://canvas"), true));
    assert!(update_task(&c, s.id, tp(json!({"goalId": g}))).unwrap_err().contains("子任务"));
    assert!(update_task(&c, r1.id, tp(json!({"parentId": r2.id}))).is_err());
}

#[test]
fn moving_a_root_task_moves_its_subtree() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let b = create_group(&c, "B").unwrap().id;
    let g = create_goal(&c, gp(json!({"groupId": b, "name": "G"}))).unwrap().id;
    create_task(&c, tp(json!({"goalId": g, "title": "already there"}))).unwrap();
    let root = create_task(&c, tp(json!({"groupId": a, "title": "root"}))).unwrap();
    let kid = create_task(&c, tp(json!({"parentId": root.id, "title": "kid"}))).unwrap();
    let grand = create_task(&c, tp(json!({"parentId": kid.id, "title": "grand"}))).unwrap();
    let moved = update_task(&c, root.id, tp(json!({"goalId": g}))).unwrap();
    assert_eq!((moved.group_id, moved.goal_id, moved.sort_order), (b, Some(g), 2));
    assert_eq!((task(&c, grand.id).unwrap().group_id, task(&c, grand.id).unwrap().goal_id), (b, Some(g)));
    let back = update_task(&c, root.id, tp(json!({"goalId": null, "groupId": a}))).unwrap();
    assert_eq!((back.group_id, back.goal_id), (a, None));
    assert_eq!(task(&c, kid.id).unwrap().goal_id, None);
}

#[test]
fn completion_cascades_down_and_up() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let p = create_task(&c, tp(json!({"groupId": a, "title": "答辩前提交"}))).unwrap().id;
    let k1 = create_task(&c, tp(json!({"parentId": p, "title": "IA Report"}))).unwrap().id;
    let k2 = create_task(&c, tp(json!({"parentId": p, "title": "Poster"}))).unwrap().id;
    let g1 = create_task(&c, tp(json!({"parentId": k2, "title": "draft"}))).unwrap().id;

    set_done(&c, k1, true).unwrap();
    assert_eq!(done_ids(&c), [k1]);
    set_done(&c, g1, true).unwrap(); // last leaf → k2 done → all children of p done → p done
    assert_eq!(done_ids(&c), [p, k1, k2, g1]);
    assert!(task(&c, p).unwrap().done_at.is_some());

    set_done(&c, g1, false).unwrap(); // reopens k2 and p, keeps k1
    assert_eq!(done_ids(&c), [k1]);
    set_done(&c, p, true).unwrap(); // whole subtree
    assert_eq!(done_ids(&c), [p, k1, k2, g1]);
    create_task(&c, tp(json!({"parentId": k2, "title": "new step"}))).unwrap(); // reopens k2 and p
    assert_eq!(done_ids(&c), [k1, g1]);
    delete_task(&c, p).unwrap();
    assert_eq!(count(&c).unwrap(), 1);
    assert!(set_done(&c, p, true).is_err());
}

#[test]
fn agenda_today_overdue_and_paused_goals() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let paused = create_goal(&c, gp(json!({"groupId": a, "name": "P", "status": "paused"}))).unwrap().id;
    let active = create_goal(&c, gp(json!({"groupId": a, "name": "Act"}))).unwrap().id;
    let mk = |title: &str, extra: serde_json::Value| {
        let mut v = json!({"groupId": a, "title": title});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        create_task(&c, tp(v)).unwrap()
    };
    let t = "2026-09-30";
    mk("plan today", json!({"planDate": t}));
    mk("due today", json!({"dueDate": t}));
    mk("in window", json!({"startDate": "2026-09-28", "dueDate": "2026-10-02"}));
    mk("planned earlier, due later", json!({"planDate": "2026-09-25", "dueDate": "2026-10-10"}));
    mk("late due", json!({"dueDate": "2026-09-28"}));
    mk("late plan", json!({"planDate": "2026-09-01"}));
    mk("future", json!({"planDate": "2026-10-01", "dueDate": "2026-10-05"}));
    mk("window not yet", json!({"startDate": "2026-10-01", "dueDate": "2026-10-02"}));
    mk("no dates", json!({}));
    create_task(&c, tp(json!({"goalId": paused, "title": "paused goal", "planDate": t}))).unwrap();
    let in_goal = create_task(&c, tp(json!({"goalId": active, "title": "active goal", "dueDate": t}))).unwrap();
    let sub = create_task(&c, tp(json!({"parentId": in_goal.id, "title": "sub", "planDate": t}))).unwrap();
    let finished = mk("finished", json!({"planDate": t}));
    set_done(&c, finished.id, true).unwrap();

    let ag = agenda(&c, t).unwrap();
    assert_eq!(titles(&ag.overdue), ["late plan", "late due"]); // earliest date first
    assert_eq!(titles(&ag.due), ["plan today", "due today", "in window", "planned earlier, due later", "active goal", "sub"]);
    let s = ag.due.iter().find(|p| p.task.id == sub.id).unwrap();
    assert_eq!((s.group_name.as_str(), s.goal_name.as_deref(), s.parent_title.as_deref()), ("A", Some("Act"), Some("active goal")));
    let today = today(&c).unwrap(); // done_at is "now", so done_today uses the real date
    assert_eq!(titles(&agenda(&c, &today).unwrap().done_today), ["finished"]);
    assert_eq!(done_between(&c, &today, &today).unwrap().iter().map(|d| d.task.task.title.as_str()).collect::<Vec<_>>(), ["finished"]);
    assert!(done_between(&c, "2020-01-01", "2020-01-07").unwrap().is_empty());
    assert!(agenda(&c, "2026-9-30").is_err());
}

#[test]
fn records_roundtrip_tree() {
    let c = memory_db();
    let rec: TodoRecord = serde_json::from_value(json!({"groups": [
        {"name": "🖥️ Diploma", "tasks": [
            {"title": "交 Project Plan", "done": true},
            {"title": "答辩前提交", "collapsed": true, "children": [{"title": "IA Report"}, {"title": "Poster", "children": [{"title": "draft", "dueDate": "2027-01-20"}]}]},
            {"title": "提交窗口", "startDate": "2027-01-22", "dueDate": "2027-01-25"}
        ]},
        {"name": "📌 Pick Up", "goals": [{"name": "Personal Website", "status": "paused", "review": "r", "tasks": [{"title": "选框架"}]}], "tasks": [{"title": "嘉信入金", "link": "https://x"},
            {"title": "周报", "taskType": "repeat", "repeatRule": "weekly:6", "dueDate": "2026-10-03", "repeatTotal": 20, "doneBefore": 6, "logs": [{"day": "2026-09-26"}]},
            {"title": "读书", "taskType": "progress", "target": 20, "unit": "本", "period": "all", "logs": [{"day": "2026-09-01", "amount": 2}]}]}
    ]}))
    .unwrap();
    assert_eq!(rec.len(), 2 + 1 + 10);
    assert_eq!(replace_all(&c, &rec).unwrap(), 13);
    let out = export(&c).unwrap();
    let a = serde_json::to_value(&out).unwrap();
    assert!(a["groups"][0]["createdAt"].is_string());
    // second trip: import the export into a fresh DB → identical export
    let c2 = memory_db();
    replace_all(&c2, &out).unwrap();
    assert_eq!(a, serde_json::to_value(export(&c2).unwrap()).unwrap());
    let d = &out.groups[0];
    assert_eq!(d.tasks[1].children[1].children[0].due_date.as_deref(), Some("2027-01-20"));
    assert!(d.tasks[0].done && d.tasks[0].done_at.is_none() && d.tasks[1].collapsed);
    assert_eq!(out.groups[1].goals[0].status, GoalStatus::Paused);
    assert_eq!(out.groups[1].tasks[1].done_before, 6);
    let reading = &out.groups[1].tasks[2];
    assert_eq!((reading.task_type, reading.target, reading.logs.len(), reading.logs[0].amount), (TaskType::Progress, Some(20), 1, 2));

    // older files: a repeat occurrence in planDate, plan dates on normal tasks
    let old: TodoRecord = serde_json::from_value(json!({"groups": [{"name": "X", "tasks": [
        {"title": "周报", "taskType": "repeat", "repeatRule": "weekly:6", "planDate": "2026-10-03"},
        {"title": "p", "planDate": "2026-10-01", "dueDate": "2026-10-05"}]}]}))
    .unwrap();
    let c3 = memory_db();
    replace_all(&c3, &old).unwrap();
    let ts = &export(&c3).unwrap().groups[0].tasks;
    assert_eq!((ts[0].plan_date.as_deref(), ts[0].due_date.as_deref()), (None, Some("2026-10-03")));
    assert_eq!((ts[1].plan_date.as_deref(), ts[1].start_date.as_deref(), ts[1].due_date.as_deref()), (None, Some("2026-10-01"), Some("2026-10-05")));
    let dateless: TodoRecord = serde_json::from_value(json!({"groups": [{"name": "X", "tasks": [{"title": "r", "taskType": "repeat", "repeatRule": "daily"}]}]})).unwrap();
    assert!(validate_records(&dateless).is_err());

    let dup: TodoRecord = serde_json::from_value(json!({"groups": [{"name": "X"}, {"name": " X "}]})).unwrap();
    assert!(validate_records(&dup).unwrap_err().contains("重复"));
    let bad: TodoRecord = serde_json::from_value(json!({"groups": [{"name": "X", "tasks": [{"title": "ok", "children": [{"title": " "}]}]}]})).unwrap();
    assert!(validate_records(&bad).is_err());
}

#[test]
fn rules_parse_and_next() {
    let next = |r: &str, anchor: &str, done: &str| Rule::parse(r).unwrap().next(anchor, done);
    assert_eq!(next("weekly:6", "2026-09-30", "2026-09-30"), "2026-10-03");
    assert_eq!(next("weekly:3,4", "2026-09-30", ""), "2026-10-01");
    assert_eq!(next("monthly:31", "2026-09-30", ""), "2026-10-31");
    assert_eq!(next("monthly:31", "2026-01-31", ""), "2026-02-28");
    assert_eq!(next("monthly:15", "2026-09-10", ""), "2026-09-15");
    assert_eq!(next("monthly:30,1,15", "2026-02-15", ""), "2026-02-28"); // 30 → month end
    assert_eq!(next("monthly:1,15,30", "2026-02-28", ""), "2026-03-01");
    let first = |r: &str, d: &str| Rule::parse(r).unwrap().first_from(d);
    assert_eq!((first("weekly:3", "2026-09-30"), first("weekly:6", "2026-09-30")), ("2026-09-30".into(), "2026-10-03".into()));
    assert_eq!((first("monthly:30", "2026-09-30"), first("every:2w", "2026-09-30")), ("2026-09-30".into(), "2026-09-30".into()));
    assert_eq!(next("every:2w", "2026-09-30", ""), "2026-10-14");
    assert_eq!(next("every:3d", "2026-09-30", ""), "2026-10-03");
    assert_eq!(next("after:30d", "2026-09-01", "2026-09-30"), "2026-10-30");
    assert_eq!(next("daily", "2026-12-31", ""), "2027-01-01");
    // 每年: the next MM-DD; every n years; 02-29 outside leap years → 02-28
    assert_eq!(next("yearly:12-31", "2026-12-31", ""), "2027-12-31");
    assert_eq!(next("yearly:12-31", "2027-01-05", "2027-01-05"), "2027-12-31"); // done late: this year's still counts
    assert_eq!(next("yearly:03-01/3", "2026-03-01", ""), "2029-03-01");
    assert_eq!(next("yearly:02-29", "2024-02-29", ""), "2025-02-28");
    assert_eq!(next("yearly:02-29", "2027-03-01", ""), "2028-02-29");
    assert_eq!((first("yearly:10-06", "2026-10-06"), first("yearly:10-05/3", "2026-10-06")), ("2026-10-06".into(), "2027-10-05".into()));
    // 完成后 in weeks / months / years (month ends kept)
    assert_eq!(next("after:2w", "", "2026-10-06"), "2026-10-20");
    assert_eq!(next("after:1m", "", "2026-01-31"), "2026-02-28");
    assert_eq!(next("after:1y", "", "2024-02-29"), "2025-02-28");
    assert_eq!(next("after:3y", "", "2026-10-06"), "2029-10-06");
    assert!(!Rule::parse("after:3y").unwrap().counted() && Rule::parse("yearly:01-01").unwrap().counted());
    for bad in ["weekly:", "weekly:8", "monthly:0", "every:3", "every:0d", "after:2x", "after:21y", "after:", "yearly:13-01", "yearly:02-30", "yearly:12-31/0", "yearly:1231", "hourly", ""] {
        assert!(Rule::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn repeat_occurrences_skip_and_end() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-09-30"; // Wednesday
    let mk = |v: serde_json::Value| {
        let mut p = json!({"groupId": a, "taskType": "repeat"});
        p.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        create_task_on(&c, tp(p), today)
    };
    let view = |id: i64| {
        let mut v = task(&c, id).unwrap();
        enrich(&c, &mut v, today).unwrap();
        v
    };
    assert!(mk(json!({"title": "x"})).unwrap_err().contains("规则"));
    // counted series: dates come from the rule (a sent date is ignored); 7 of 10 done before
    let t = mk(json!({"title": "周报", "repeatRule": "weekly:6", "repeatTotal": 10, "doneCount": 7, "dueDate": "2020-01-01", "planDate": "2020-01-01"})).unwrap();
    assert_eq!((t.due_date.as_deref(), t.plan_date.as_deref(), t.count, t.last_date.as_deref()), (Some("2026-10-03"), None, 7, Some("2026-10-17")));
    assert!(create_task_on(&c, tp(json!({"parentId": t.id, "title": "sub"})), today).is_err());
    set_done_on(&c, t.id, true, "2026-10-02").unwrap(); // early: the next one is still after 10-03
    let u = view(t.id);
    assert_eq!((u.due_date.as_deref(), u.count, u.done), (Some("2026-10-10"), 8, false));
    skip_on(&c, t.id, "2026-10-09").unwrap(); // not counted
    assert_eq!(task(&c, t.id).unwrap().due_date.as_deref(), Some("2026-10-17"));
    set_done_on(&c, t.id, true, "2026-10-20").unwrap(); // late: the next one comes after the finish day
    assert_eq!((view(t.id).due_date.as_deref(), view(t.id).count), (Some("2026-10-24"), 9));
    set_done_on(&c, t.id, true, "2026-10-24").unwrap(); // 10th → series ends
    assert_eq!((view(t.id).done, view(t.id).count, view(t.id).last_date), (true, 10, None));
    assert!(skip_on(&c, t.id, "2026-10-25").is_err());
    assert!(update_task_on(&c, t.id, tp(json!({"doneCount": 2})), today).unwrap_err().contains("不能少于")); // 3 logged
    assert!(update_task_on(&c, t.id, tp(json!({"doneCount": 11})), today).is_err()); // more than the total
    assert!(!update_task_on(&c, t.id, tp(json!({"repeatTotal": 12})), today).unwrap().done); // reopened
    let u = update_task_on(&c, t.id, tp(json!({"repeatRule": "weekly:1"})), "2026-10-25").unwrap(); // new rule: re-planned
    assert_eq!(u.due_date.as_deref(), Some("2026-10-26"));
    let u = update_task_on(&c, t.id, tp(json!({"title": "周报 v2"})), "2026-11-30").unwrap(); // other edits keep the date
    assert_eq!(u.due_date.as_deref(), Some("2026-10-26"));

    // monthly: several days a month, counted like weekly ones (dates from today)
    let m = mk(json!({"title": "房租", "repeatRule": "monthly:31,15", "planDate": "2026-10-01", "repeatUntil": "2026-11-20", "repeatTotal": 3})).unwrap();
    assert_eq!((m.due_date.as_deref(), m.plan_date, m.repeat_until, m.last_date.as_deref()), (Some("2026-09-30"), None, None, Some("2026-10-31")));
    set_done_on(&c, m.id, true, "2026-09-30").unwrap();
    assert_eq!(task(&c, m.id).unwrap().due_date.as_deref(), Some("2026-10-15"));
    set_done_on(&c, m.id, true, "2026-10-15").unwrap();
    set_done_on(&c, m.id, true, "2026-10-31").unwrap(); // 3 of 3
    assert!(task(&c, m.id).unwrap().done);

    // after: first on its start day (today if that has passed), then n days after each finish
    let hair = mk(json!({"title": "理发", "repeatRule": "after:30d", "planDate": "2026-10-05", "repeatUntil": "2026-12-01"})).unwrap();
    assert_eq!((hair.due_date.as_deref(), hair.repeat_until), (Some("2026-10-05"), None));
    set_done_on(&c, hair.id, true, "2026-10-07").unwrap();
    assert_eq!(task(&c, hair.id).unwrap().due_date.as_deref(), Some("2026-11-06"));
    assert_eq!(mk(json!({"title": "p", "repeatRule": "after:7d", "planDate": "2026-09-01"})).unwrap().due_date.as_deref(), Some(today));
    // switching back to normal clears the repeat fields; the occurrence stays as its deadline
    let n = update_task_on(&c, hair.id, tp(json!({"taskType": "normal"})), today).unwrap();
    assert_eq!((n.task_type, n.repeat_rule, n.plan_date, n.due_date.as_deref()), (TaskType::Normal, None, None, Some("2026-11-06")));
    assert!(!agenda(&c, today).unwrap().due.iter().any(|p| p.task.title == "房租")); // series start is not a day to do it
}

#[test]
fn checkin_streak_backfill_and_target() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    assert!(create_task(&c, tp(json!({"groupId": a, "title": "x", "taskType": "checkin", "repeatRule": "every:2d"}))).is_err());
    let open = create_task(&c, tp(json!({"groupId": a, "title": "open", "taskType": "checkin", "repeatRule": "daily", "repeatTotal": 9}))).unwrap();
    assert_eq!((open.start_date, open.due_date, open.repeat_total), (None, None, None)); // 不设: no range, no target
    let t = create_task(&c, tp(json!({"groupId": a, "title": "背单词", "taskType": "checkin", "repeatRule": "weekly:1,2,3,4,5",
        "planDate": "2026-01-01", "startDate": "2026-09-21", "dueDate": "2026-10-02"}))).unwrap();
    assert_eq!((t.plan_date.as_deref(), t.start_date.as_deref()), (None, Some("2026-09-21")));
    let today = "2026-09-30"; // Wednesday
    let view = |d: &str| {
        let mut v = task(&c, t.id).unwrap();
        enrich(&c, &mut v, d).unwrap();
        v
    };
    log_on(&c, t.id, "2026-09-28", 1, today).unwrap(); // Mon
    log_on(&c, t.id, "2026-09-29", 1, today).unwrap(); // Tue
    assert!(log_on(&c, t.id, "2026-09-27", 1, today).is_err()); // Sunday: not scheduled
    assert!(log_on(&c, t.id, "2026-10-01", 1, today).is_err()); // future
    assert!(log_on(&c, t.id, "2026-09-18", 1, today).is_err()); // before the start
    let v = view(today);
    assert_eq!((v.count, v.streak, v.logged_today), (2, 2, false)); // today still open
    set_done_on(&c, t.id, true, today).unwrap();
    let v = view(today);
    assert_eq!((v.count, v.streak, v.logged_today, v.done), (3, 3, true, false));
    log_on(&c, t.id, "2026-09-25", 1, today).unwrap(); // back-fill Fri
    assert_eq!((view(today).count, view(today).streak), (4, 4));
    log_on(&c, t.id, "2026-09-25", 1, today).unwrap(); // same day again = un-check
    assert_eq!(view("2026-10-02").streak, 0); // Thu 10-01 missed
    set_done_on(&c, t.id, false, today).unwrap(); // undo today's check-in
    assert_eq!(view(today).count, 2);
    // in 今天 only inside the range; once the range is over the sweep completes it
    assert!(agenda(&c, "2026-10-01").unwrap().due.iter().any(|p| p.task.id == t.id));
    assert!(!agenda(&c, "2026-10-05").unwrap().due.iter().any(|p| p.task.id == t.id));
    assert_eq!(close_ended(&c, "2026-10-02").unwrap(), 0);
    assert_eq!(close_ended(&c, "2026-10-03").unwrap(), 1);
    assert!(task(&c, t.id).unwrap().done && !task(&c, open.id).unwrap().done);
    // moving the end later reopens it
    assert!(!update_task_on(&c, t.id, tp(json!({"dueDate": "2026-10-31"})), "2026-10-03").unwrap().done);
}

/// 「已放弃」 is gone: it can't be set any more, and old data files import it as 暂停.
#[test]
fn no_abandoned_goals() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    assert!(create_goal(&c, serde_json::from_value(json!({"groupId": a, "name": "x", "status": "abandoned"})).unwrap()).is_err());
    let g = create_goal(&c, serde_json::from_value(json!({"groupId": a, "name": "G"})).unwrap()).unwrap().id;
    assert!(update_goal(&c, g, serde_json::from_value(json!({"status": "abandoned"})).unwrap()).is_err());
    let rec: TodoRecord = serde_json::from_value(json!({"groups": [{"name": "B", "goals": [{"name": "旧", "status": "abandoned"}]}]})).unwrap();
    replace_all(&c, &rec).unwrap();
    assert_eq!(goals(&c).unwrap()[0].status, GoalStatus::Paused);
}

/// Every scheduled day of the 时间段 checked → done at once (not only when the range is over);
/// un-checking one of them reopens it. Without a start the range begins on the day it was added.
#[test]
fn checkin_done_when_every_day_is_checked() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let g = create_goal(&c, serde_json::from_value(json!({"groupId": a, "name": "G"})).unwrap()).unwrap().id;
    let t = create_task(&c, tp(json!({"goalId": g, "title": "早起", "taskType": "checkin", "repeatRule": "daily", "startDate": "2099-10-05", "dueDate": "2099-10-07"}))).unwrap();
    log_on(&c, t.id, "2099-10-05", 1, "2099-10-07").unwrap();
    log_on(&c, t.id, "2099-10-06", 1, "2099-10-07").unwrap();
    assert!(!task(&c, t.id).unwrap().done);
    set_done_on(&c, t.id, true, "2099-10-07").unwrap(); // the last day
    assert!(task(&c, t.id).unwrap().done);
    assert_eq!((goal(&c, g).unwrap().done, goal(&c, g).unwrap().total), (1, 1)); // the goal sees it
    log_on(&c, t.id, "2099-10-06", 1, "2099-10-07").unwrap(); // un-check a day
    assert!(!task(&c, t.id).unwrap().done);
    // weekly: only the scheduled days matter
    let w = create_task(&c, tp(json!({"groupId": a, "title": "周会", "taskType": "checkin", "repeatRule": format!("weekly:{}", common::weekday("2099-10-05")), "startDate": "2099-10-05", "dueDate": "2099-10-11"}))).unwrap();
    log_on(&c, w.id, "2099-10-05", 1, "2099-10-06").unwrap();
    assert!(task(&c, w.id).unwrap().done);
    // only an end date: from the day it was added (the screenshot's case)
    let today = today(&c).unwrap();
    let s = create_task(&c, tp(json!({"groupId": a, "title": "今天", "taskType": "checkin", "repeatRule": "daily", "dueDate": today}))).unwrap();
    set_done_on(&c, s.id, true, &today).unwrap();
    assert!(task(&c, s.id).unwrap().done);
    // checked in under the old rule (still open) → the daily sweep completes it
    let old = create_task(&c, tp(json!({"groupId": a, "title": "旧", "taskType": "checkin", "repeatRule": "daily", "startDate": "2099-10-05", "dueDate": "2099-10-06"}))).unwrap();
    c.execute("INSERT INTO todo_logs (task_id, day) VALUES (?1, '2099-10-05'), (?1, '2099-10-06')", [old.id]).unwrap();
    assert!(!task(&c, old.id).unwrap().done);
    assert_eq!(close_ended(&c, "2099-10-06").unwrap(), 1);
    assert!(task(&c, old.id).unwrap().done);
    // no end date: never completes by itself
    let open = create_task(&c, tp(json!({"groupId": a, "title": "一直", "taskType": "checkin", "repeatRule": "daily"}))).unwrap();
    set_done_on(&c, open.id, true, &today).unwrap();
    assert!(!task(&c, open.id).unwrap().done);
}

#[test]
fn progress_counts_toward_target() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    assert!(create_task(&c, tp(json!({"groupId": a, "title": "x", "taskType": "progress"}))).is_err());
    let books = create_task(&c, tp(json!({"groupId": a, "title": "读书", "taskType": "progress", "target": 3, "unit": "本", "period": "week"}))).unwrap();
    assert_eq!(books.period, Some(Period::All)); // per-period counting was dropped
    set_done_on(&c, books.id, true, "2026-09-30").unwrap();
    log_on(&c, books.id, "2026-09-30", 2, "2026-09-30").unwrap();
    let v = task_view(&c, books.id).unwrap();
    assert_eq!((v.done, v.count, v.total_amount), (true, 3, 3));
    let newest = logs(&c, books.id).unwrap()[0].id;
    delete_log(&c, newest).unwrap(); // back to 1 → reopened
    assert!(!task(&c, books.id).unwrap().done);
    assert!(log_on(&c, books.id, "2026-09-30", 0, "2026-09-30").is_err());
    // a time range works as for normal tasks: 今天 every day inside it
    let cv = create_task(&c, tp(json!({"groupId": a, "title": "投简历", "taskType": "progress", "target": 5, "startDate": "2026-09-28", "dueDate": "2026-10-04"}))).unwrap();
    assert!(agenda(&c, "2026-09-30").unwrap().due.iter().any(|p| p.task.id == cv.id));
    assert!(agenda(&c, "2026-10-06").unwrap().overdue.iter().any(|p| p.task.id == cv.id));
}

#[test]
fn today_review_and_month_with_types() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = today(&c).unwrap();
    let ck = create_task(&c, tp(json!({"groupId": a, "title": "打卡", "taskType": "checkin", "repeatRule": "daily", "planDate": today}))).unwrap();
    let rep = create_task(&c, tp(json!({"groupId": a, "title": "周报", "taskType": "repeat", "repeatRule": "daily", "repeatTotal": 2}))).unwrap();
    assert_eq!(titles(&agenda(&c, &today).unwrap().due), ["打卡", "周报"]);
    set_done(&c, ck.id, true).unwrap();
    set_done(&c, rep.id, true).unwrap();
    let ag = agenda(&c, &today).unwrap();
    assert!(ag.due.is_empty()); // 周报 moved on to tomorrow
    assert_eq!(titles(&ag.done_today), ["打卡", "周报"]);
    let rv = done_between(&c, &today, &today).unwrap();
    let d: Vec<_> = rv.iter().map(|x| (x.task.task.title.as_str(), x.detail.as_deref())).collect();
    assert_eq!(d, [("打卡", Some("打卡")), ("周报", Some("第 1 次"))]);

    let water = create_task(&c, tp(json!({"groupId": a, "title": "浇花", "taskType": "repeat", "repeatRule": "every:2d"}))).unwrap();
    let cal = month(&c, &today, &common::add_days(&today, 6)).unwrap();
    let of = |id: i64| cal.iter().filter(|x| x.task.task.id == id).map(|x| (x.what.as_str(), x.detail.clone())).collect::<Vec<_>>();
    assert_eq!(
        of(water.id),
        [("due", None), ("next", Some("第 2 次".into())), ("next", Some("第 3 次".into())), ("next", Some("第 4 次".into()))]
    );
    assert_eq!(of(rep.id), [("due", None), ("done", Some("第 1 次".into()))]); // tomorrow is the 2nd of 2: no more projections
    assert!(of(ck.id).iter().all(|(w, _)| *w == "done")); // check-ins only show when done
}

#[test]
fn reorder_siblings_goals_groups() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let b = create_group(&c, "B").unwrap().id;
    reorder_groups(&c, &[b, a]).unwrap();
    assert_eq!(groups(&c).unwrap().iter().map(|g| g.id).collect::<Vec<_>>(), [b, a]);
    let mk = |t: &str| create_task(&c, tp(json!({"groupId": a, "title": t}))).unwrap().id;
    let (t1, t2, t3) = (mk("1"), mk("2"), mk("3"));
    let sub = create_task(&c, tp(json!({"parentId": t1, "title": "s"}))).unwrap().id;
    reorder_tasks(&c, &[t3, t1, t2]).unwrap();
    assert_eq!(tasks(&c, Some(a), None).unwrap().iter().filter(|t| t.parent_id.is_none()).map(|t| t.id).collect::<Vec<_>>(), [t3, t1, t2]);
    reorder_tasks(&c, &[t2, t3]).unwrap(); // part of the list (e.g. the undone ones): t1 keeps its slot
    assert_eq!(tasks(&c, Some(a), None).unwrap().iter().filter(|t| t.parent_id.is_none()).map(|t| t.id).collect::<Vec<_>>(), [t2, t1, t3]);
    assert!(reorder_tasks(&c, &[t3, t1, t2, sub]).is_err()); // not siblings
    let g1 = create_goal(&c, gp(json!({"groupId": a, "name": "g1"}))).unwrap().id;
    let g2 = create_goal(&c, gp(json!({"groupId": a, "name": "g2"}))).unwrap().id;
    reorder_goals(&c, a, &[g2, g1]).unwrap();
    assert_eq!(goals(&c).unwrap().iter().map(|g| g.id).collect::<Vec<_>>(), [g2, g1]);
}

// ---------- 完成时间 ----------

/// The local day a task was done.
fn done_day(c: &Connection, id: i64) -> Option<String> {
    c.query_row("SELECT date(done_at, 'localtime') FROM todo_tasks WHERE id = ?1", [id], |r| r.get(0)).unwrap()
}

fn log_days(c: &Connection, id: i64) -> Vec<String> {
    logs(c, id).unwrap().into_iter().map(|l| l.day).collect()
}

#[test]
fn done_on_another_day_is_its_local_noon() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = today(&c).unwrap();
    let (yesterday, before) = (common::add_days(&today, -1), common::add_days(&today, -2));
    let t = create_task(&c, tp(json!({"groupId": a, "title": "t"}))).unwrap().id;
    let at = |id: i64| task(&c, id).unwrap().done_at.unwrap();
    let local = |s: &str| -> String { c.query_row("SELECT strftime('%Y-%m-%d %H:%M:%S', ?1, 'localtime')", [s], |r| r.get(0)).unwrap() };

    set_done_day(&c, t, true, Some(&yesterday), &today).unwrap();
    let noon = at(t);
    assert_eq!(local(&noon), format!("{yesterday} 12:00:00"));
    assert!(noon.len() == 24 && noon.ends_with(".000Z"), "{noon}");
    assert_eq!(done_between(&c, &yesterday, &yesterday).unwrap().len(), 1);
    assert!(done_between(&c, &today, &today).unwrap().is_empty() && agenda(&c, &today).unwrap().done_today.is_empty());
    assert!(month(&c, &yesterday, &yesterday).unwrap().iter().any(|x| x.what == "done" && x.day == yesterday));

    // done again on a day: moves there; the same day keeps the time it has; no day: stays
    set_done_day(&c, t, true, Some(&before), &today).unwrap();
    assert_eq!(done_day(&c, t), Some(before.clone()));
    c.execute("UPDATE todo_tasks SET done_at = strftime('%Y-%m-%dT%H:%M:%fZ', ?1 || ' 21:15:03', 'utc') WHERE id = ?2", params![before, t]).unwrap();
    let evening = at(t);
    update_task(&c, t, tp(json!({"doneOn": before, "title": "t2"}))).unwrap();
    assert_eq!(at(t), evening);
    set_done(&c, t, true).unwrap();
    assert_eq!(at(t), evening);
    // today: now
    update_task(&c, t, tp(json!({"doneOn": today}))).unwrap();
    let now: f64 = c.query_row("SELECT (julianday('now') - julianday(?1)) * 86400", [at(t)], |r| r.get(0)).unwrap();
    assert!((0.0..60.0).contains(&now), "{now}");

    let tomorrow = common::add_days(&today, 1);
    for e in [
        set_done_day(&c, t, true, Some(&tomorrow), &today).unwrap_err(),
        update_task(&c, t, tp(json!({"doneOn": tomorrow}))).unwrap_err(),
        create_task(&c, tp(json!({"groupId": a, "title": "x", "doneOn": tomorrow}))).unwrap_err(),
    ] {
        assert_eq!(e, "不能是未来的日子");
    }
    assert!(update_task(&c, t, tp(json!({"doneOn": "昨天"}))).is_err() && set_done_day(&c, t, true, Some("2026-02-30"), &today).is_err());
    assert_eq!((count(&c).unwrap(), done_day(&c, t)), (2, Some(today.clone()))); // the group and t

    // null: not done; a patch without the field leaves it, an old one done at no known time too
    assert!(!update_task(&c, t, tp(json!({"doneOn": null}))).unwrap().done);
    assert!(!update_task(&c, t, tp(json!({"doneOn": null}))).unwrap().done);
    assert!(update_task(&c, t, tp(json!({"doneOn": yesterday}))).unwrap().done); // not ticked: filling the day ticks it
    c.execute("UPDATE todo_tasks SET done_at = NULL WHERE id = ?1", [t]).unwrap();
    let old = update_task(&c, t, tp(json!({"title": "t3"}))).unwrap();
    assert!(old.done && old.done_at.is_none());
    update_task(&c, t, tp(json!({"doneOn": yesterday}))).unwrap();
    assert_eq!(done_day(&c, t), Some(yesterday));
}

#[test]
fn done_days_go_down_and_up_the_tree() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let on = |id: i64, day: &str| set_done_day(&c, id, true, Some(day), today).unwrap();
    let day = |id: i64| done_day(&c, id).unwrap_or_default();
    let top = create_task(&c, tp(json!({"groupId": a, "title": "top"}))).unwrap().id;
    let mid = create_task(&c, tp(json!({"parentId": top, "title": "mid"}))).unwrap().id;
    let k1 = create_task(&c, tp(json!({"parentId": mid, "title": "k1"}))).unwrap().id;
    let k2 = create_task(&c, tp(json!({"parentId": mid, "title": "k2"}))).unwrap().id;

    // the last child ticked was done before the other one: the ones above were done when the later one was
    on(k1, "2026-10-10");
    on(k2, "2026-10-05");
    assert_eq!((day(k1).as_str(), day(k2).as_str(), day(mid).as_str(), day(top).as_str()), ("2026-10-10", "2026-10-05", "2026-10-10", "2026-10-10"));
    // k2 wasn't what ended them: they stay until it is the last
    update_task_on(&c, k2, tp(json!({"doneOn": "2026-10-07"})), today).unwrap();
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-10", "2026-10-10"));
    // k1 was: they follow it, to the last of the children
    on(k1, "2026-10-01");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-07", "2026-10-07"));
    // a level done on a day of its own stays, and so does what is above it
    on(mid, "2026-10-15");
    assert_eq!((day(k1).as_str(), day(k2).as_str(), day(top).as_str()), ("2026-10-01", "2026-10-07", "2026-10-15"));
    on(k2, "2026-10-08");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-15", "2026-10-15"));

    // down: what gets ticked along takes the day, what was done keeps its own
    set_done_on(&c, k2, false, today).unwrap();
    assert_eq!(done_ids(&c), [k1]);
    on(top, "2026-10-18");
    assert_eq!((day(top).as_str(), day(mid).as_str(), day(k2).as_str(), day(k1).as_str()), ("2026-10-18", "2026-10-18", "2026-10-18", "2026-10-01"));

    // added as done: a done parent stays as it is; the last open child missing, the parent closes
    let k3 = create_task_on(&c, tp(json!({"parentId": mid, "title": "k3", "doneOn": "2026-10-02"})), today).unwrap();
    assert!(k3.done && day(k3.id) == "2026-10-02" && day(mid) == "2026-10-18");
    create_task_on(&c, tp(json!({"parentId": mid, "title": "k4", "doneOn": null})), today).unwrap();
    assert_eq!(done_ids(&c), [k1, k2, k3.id]);
    let lone = create_task_on(&c, tp(json!({"groupId": a, "title": "lone"})), today).unwrap().id;
    create_task_on(&c, tp(json!({"parentId": lone, "title": "only", "doneOn": "2026-10-03"})), today).unwrap();
    assert_eq!(day(lone), "2026-10-03");
    // clearing it is unchecking: the ones above open again
    update_task_on(&c, k3.id, tp(json!({"doneOn": null})), today).unwrap();
    assert!(!task(&c, k3.id).unwrap().done);
}

/// A parent follows when it was done on the day of the last of its children (as they were before the change), whichever
/// of them moves; one done on a day of its own stays, and so does everything above it.
#[test]
fn a_parent_done_with_its_children_follows_the_last_of_them() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let mk = |title: &str, parent: Option<i64>| create_task(&c, tp(match parent { Some(p) => json!({"parentId": p, "title": title}), None => json!({"groupId": a, "title": title}) })).unwrap().id;
    let on = |id: i64, day: &str| set_done_day(&c, id, true, Some(day), today).unwrap();
    let day = |id: i64| done_day(&c, id).unwrap_or_default();
    let top = mk("top", None);
    let (mid, side) = (mk("mid", Some(top)), mk("side", Some(top)));
    let (k1, k2) = (mk("k1", Some(mid)), mk("k2", Some(mid)));
    on(side, "2026-10-12");
    on(k1, "2026-10-10");
    on(k2, "2026-10-05");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-10", "2026-10-12"));
    // the earlier one becomes the last: later than mid, not than side
    on(k2, "2026-10-11");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-11", "2026-10-12"));
    // past side too: both
    on(k1, "2026-10-15");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-15", "2026-10-15"));
    // and back: each to the last of its own children
    on(k1, "2026-10-01");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-11", "2026-10-12"));
    // an old one done at no known time gets its day
    c.execute("UPDATE todo_tasks SET done_at = NULL WHERE id = ?1", [k1]).unwrap();
    on(k1, "2026-10-13");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-13", "2026-10-13"));
    // one added already done: the same
    let add = |d: &str| create_task_on(&c, tp(json!({"parentId": mid, "title": "late", "doneOn": d})), today).unwrap();
    add("2026-10-02");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-13", "2026-10-13"));
    delete_task(&c, add("2026-10-18").id).unwrap();
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-18", "2026-10-18"));
    // mid on a day of its own: a child going past it doesn't move it
    on(mid, "2026-10-14");
    on(k2, "2026-10-16");
    add("2026-10-17");
    assert_eq!((day(mid).as_str(), day(top).as_str()), ("2026-10-14", "2026-10-14"));
}

/// 「今天」 is the caller's: a card proposed before midnight and confirmed after it.
#[test]
fn done_without_a_day_is_done_on_the_callers_today() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let yesterday = common::add_days(&today(&c).unwrap(), -1);
    let t = create_task(&c, tp(json!({"groupId": a, "title": "t"}))).unwrap().id;
    set_done_on(&c, t, true, &yesterday).unwrap();
    assert_eq!(done_day(&c, t), Some(yesterday));
}

#[test]
fn a_repeat_done_on_an_earlier_day() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let mk = |rule: &str, more: serde_json::Value, today: &str| {
        let mut p = json!({"groupId": a, "title": rule, "taskType": "repeat", "repeatRule": rule});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        create_task_on(&c, tp(p), today).unwrap().id
    };
    let due = |id: i64| task(&c, id).unwrap().due_date.unwrap();
    let today = "2026-10-20";

    // 完成后再过多久: from the day it was done
    let hair = mk("after:30d", json!({}), "2026-10-01");
    set_done_day(&c, hair, true, Some("2026-10-05"), today).unwrap();
    assert_eq!((log_days(&c, hair), due(hair)), (vec!["2026-10-05".to_string()], "2026-11-04".to_string()));
    // one before that filled in late: the last one still counts
    set_done_day(&c, hair, true, Some("2026-09-01"), today).unwrap();
    assert_eq!(due(hair), "2026-11-04");
    // moving the last one moves the next date; moving an older one doesn't, unless it becomes the last
    let id = |day: &str| logs(&c, hair).unwrap().into_iter().find(|l| l.day == day).unwrap().id;
    move_log(&c, id("2026-10-05"), "2026-10-08", today).unwrap();
    assert_eq!(due(hair), "2026-11-07");
    move_log(&c, id("2026-09-01"), "2026-09-02", today).unwrap();
    assert_eq!(due(hair), "2026-11-07");
    move_log(&c, id("2026-10-08"), "2026-08-20", today).unwrap();
    assert_eq!((log_days(&c, hair), due(hair)), (vec!["2026-09-02".to_string(), "2026-08-20".into()], "2026-10-02".to_string()));
    move_log(&c, id("2026-08-20"), "2026-10-10", today).unwrap();
    assert_eq!(due(hair), "2026-11-09");
    // a skipped one: the date no longer comes from the last record
    skip_on(&c, hair, today).unwrap();
    assert_eq!(due(hair), "2026-11-19");
    move_log(&c, id("2026-10-10"), "2026-10-11", today).unwrap();
    assert_eq!(due(hair), "2026-11-19");
    assert_eq!(move_log(&c, id("2026-10-11"), "2026-10-21", today).unwrap_err(), "不能是未来的日子");
    assert!(move_log(&c, id("2026-10-11"), "10/11", today).is_err() && move_log(&c, 9999, "2026-10-11", today).is_err());

    // the other rules count from the date itself
    let paper = mk("weekly:6", json!({"repeatTotal": 2}), "2026-10-01"); // 10-03
    set_done_day(&c, paper, true, Some("2026-10-02"), today).unwrap();
    assert_eq!(due(paper), "2026-10-10");
    let first = logs(&c, paper).unwrap()[0].id;
    move_log(&c, first, "2026-10-01", today).unwrap();
    assert_eq!(due(paper), "2026-10-10");
    // not over yet: no 完成时间 of its own
    assert!(update_task_on(&c, paper, tp(json!({"doneOn": "2026-10-02"})), today).unwrap_err().contains("这一次"));
    assert!(update_task_on(&c, paper, tp(json!({"doneOn": null})), today).is_err());
    assert!(create_task_on(&c, tp(json!({"groupId": a, "title": "r", "taskType": "repeat", "repeatRule": "daily", "doneOn": "2026-10-02"})), today).is_err());

    // done as many times as it takes: over on the day of the last one, which moves with its record
    set_done_day(&c, paper, true, Some("2026-10-09"), today).unwrap();
    assert_eq!((task(&c, paper).unwrap().done, done_day(&c, paper).as_deref()), (true, Some("2026-10-09")));
    let last = logs(&c, paper).unwrap()[0].id;
    move_log(&c, last, "2026-10-12", today).unwrap();
    assert_eq!(done_day(&c, paper).as_deref(), Some("2026-10-12"));
    move_log(&c, first, "2026-10-14", today).unwrap(); // was not the last
    assert_eq!(done_day(&c, paper).as_deref(), Some("2026-10-12"));
    move_log(&c, last, "2026-10-04", today).unwrap(); // now the other one is
    assert_eq!(done_day(&c, paper).as_deref(), Some("2026-10-14"));
    // its own day can be set too; it can't be cleared there
    assert_eq!(done_day(&c, update_task_on(&c, paper, tp(json!({"doneOn": "2026-10-16"})), today).unwrap().id).as_deref(), Some("2026-10-16"));
    assert!(update_task_on(&c, paper, tp(json!({"doneOn": null})), today).is_err());
    move_log(&c, first, "2026-10-13", today).unwrap(); // a day of its own: stays
    assert_eq!((done_day(&c, paper).as_deref(), logs(&c, paper).unwrap().len()), (Some("2026-10-16"), 2));
    set_done_day(&c, paper, true, Some("2026-10-15"), today).unwrap(); // over: no third time
    assert_eq!((done_day(&c, paper).as_deref(), logs(&c, paper).unwrap().len()), (Some("2026-10-15"), 2));
}

/// 完成后再过多久: taking the last record away counts from the one left; none left, the date it began with.
#[test]
fn deleting_the_last_record_of_an_after_rule_takes_the_next_date_back() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let due = |id: i64| task(&c, id).unwrap().due_date.unwrap();
    let mk = |more: serde_json::Value| {
        let mut p = json!({"groupId": a, "title": "理发", "taskType": "repeat", "repeatRule": "after:30d"});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        create_task_on(&c, tp(p), "2026-10-01").unwrap().id
    };
    let id = |t: i64, day: &str| logs(&c, t).unwrap().into_iter().find(|l| l.day == day).unwrap().id;
    let hair = mk(json!({}));
    for d in ["2026-10-01", "2026-10-15"] {
        set_done_day(&c, hair, true, Some(d), today).unwrap();
    }
    assert_eq!(due(hair), "2026-11-14");
    delete_log_on(&c, id(hair, "2026-10-15"), today).unwrap();
    assert_eq!(due(hair), "2026-10-31");
    // so the one left still moves it
    move_log(&c, id(hair, "2026-10-01"), "2026-10-03", today).unwrap();
    assert_eq!(due(hair), "2026-11-02");
    // an older one taken away changes nothing
    set_done_day(&c, hair, true, Some("2026-09-01"), today).unwrap();
    delete_log_on(&c, id(hair, "2026-09-01"), today).unwrap();
    assert_eq!(due(hair), "2026-11-02");
    // none left: due now, or from its start
    delete_log_on(&c, id(hair, "2026-10-03"), today).unwrap();
    assert_eq!(due(hair), today);
    for start in ["2026-10-10", "2026-10-25"] {
        let t = mk(json!({"planDate": start}));
        assert_eq!(due(t), start);
        set_done_day(&c, t, true, Some("2026-10-18"), today).unwrap();
        delete_log_on(&c, id(t, "2026-10-18"), today).unwrap();
        assert_eq!(due(t), start);
    }
    // a skipped one: the date doesn't come from the records
    set_done_day(&c, hair, true, Some("2026-10-05"), today).unwrap();
    skip_on(&c, hair, today).unwrap();
    delete_log_on(&c, id(hair, "2026-10-05"), today).unwrap();
    assert_eq!(due(hair), "2026-11-19");
}

/// An earlier record gone or moved past the day it was full: full on the day it is without it.
#[test]
fn progress_no_longer_full_on_its_day_was_full_later() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let mk = || {
        let t = create_task(&c, tp(json!({"groupId": a, "title": "t", "taskType": "progress", "target": 2}))).unwrap().id;
        ["2026-10-01", "2026-10-03", "2026-10-05", "2026-10-08"].iter().for_each(|d| log_on(&c, t, d, 1, today).unwrap());
        assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-03"));
        (t, logs(&c, t).unwrap().last().unwrap().id)
    };
    let (t, first) = mk();
    delete_log_on(&c, first, today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-05"));
    let (t, first) = mk();
    move_log(&c, first, "2026-10-02", today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-03"));
    move_log(&c, first, "2026-10-07", today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-05"));
}

#[test]
fn progress_filled_up_late_ended_with_its_last_record() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let parent = create_task(&c, tp(json!({"groupId": a, "title": "p"}))).unwrap().id;
    let t = create_task(&c, tp(json!({"parentId": parent, "title": "读书", "taskType": "progress", "target": 3}))).unwrap().id;
    assert!(update_task_on(&c, t, tp(json!({"doneOn": "2026-10-01"})), today).unwrap_err().contains("数量"));
    set_done_day(&c, t, true, Some("2026-10-09"), today).unwrap(); // +1 on that day
    log_on(&c, t, "2026-10-06", 2, today).unwrap(); // full, by an earlier day
    assert_eq!((done_day(&c, t).as_deref(), done_day(&c, parent).as_deref()), (Some("2026-10-09"), Some("2026-10-09")));
    let ls = logs(&c, t).unwrap();
    move_log(&c, ls[0].id, "2026-10-11", today).unwrap(); // the parent was done along with it
    assert_eq!((done_day(&c, t).as_deref(), done_day(&c, parent).as_deref()), (Some("2026-10-11"), Some("2026-10-11")));
    log_on(&c, t, "2026-10-12", 5, today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-11")); // more of it later doesn't move the day it was full
    update_task_on(&c, t, tp(json!({"target": 9})), today).unwrap();
    assert!(!task(&c, t).unwrap().done && !task(&c, parent).unwrap().done);
    update_task_on(&c, t, tp(json!({"target": 6})), today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-12"));
    delete_log(&c, ls[0].id).unwrap(); // 7 left: still full, still ended with the same record
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-12"));
    log_on(&c, t, "2026-10-13", 5, today).unwrap();
    update_task_on(&c, t, tp(json!({"doneOn": "2026-10-13"})), today).unwrap();
    let last = logs(&c, t).unwrap()[0].id;
    delete_log(&c, last).unwrap(); // the record it ended with is gone, the rest fill it
    assert_eq!((task(&c, t).unwrap().done, done_day(&c, t).as_deref()), (true, Some("2026-10-12")));
}

#[test]
fn checkins_done_on_a_day_and_moved() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let t = create_task_on(&c, tp(json!({"groupId": a, "title": "晨跑", "taskType": "checkin", "repeatRule": "weekly:1,2,3,4,5", "startDate": "2026-10-05", "dueDate": "2026-10-08"})), "2026-10-05").unwrap().id;
    let today = "2026-10-08";
    set_done_day(&c, t, true, Some("2026-10-05"), today).unwrap();
    set_done_day(&c, t, true, Some("2026-10-05"), today).unwrap(); // stays checked
    assert_eq!(log_days(&c, t), ["2026-10-05"]);
    for off in ["2026-10-04", "2026-10-02"] {
        assert_eq!(set_done_day(&c, t, true, Some(off), today).unwrap_err(), "这天不用打卡");
    }
    assert!(update_task_on(&c, t, tp(json!({"doneOn": "2026-10-05"})), today).unwrap_err().contains("打卡"));
    set_done_day(&c, t, true, Some("2026-10-06"), today).unwrap();
    let last = logs(&c, t).unwrap()[0].id;
    assert_eq!(move_log(&c, last, "2026-10-05", today).unwrap_err(), "这天已经打过卡了");
    assert_eq!(move_log(&c, last, "2026-10-02", today).unwrap_err(), "这天不用打卡");
    move_log(&c, last, "2026-10-07", today).unwrap();
    assert_eq!(log_days(&c, t), ["2026-10-07", "2026-10-05"]);
    // every day checked, the last one filled in late: done on the last day checked
    set_done_day(&c, t, true, Some("2026-10-08"), today).unwrap();
    set_done_day(&c, t, true, Some("2026-10-06"), today).unwrap();
    assert_eq!(done_day(&c, t).as_deref(), Some("2026-10-08"));
    // over with days missing: closed by the sweep, on the day it runs
    let over = create_task_on(&c, tp(json!({"groupId": a, "title": "喝水", "taskType": "checkin", "repeatRule": "daily", "startDate": "2026-10-05", "dueDate": "2026-10-08"})), today).unwrap().id;
    set_done_day(&c, over, true, Some("2026-10-06"), today).unwrap();
    assert_eq!(close_ended(&c, "2026-10-09").unwrap(), 1);
    assert_eq!(done_day(&c, over), Some(super::today(&c).unwrap()));
}

/// 导出 keeps when things were done to the millisecond, and every record's day, amount and time.
#[test]
fn done_times_and_records_roundtrip() {
    let c = memory_db();
    let a = create_group(&c, "A").unwrap().id;
    let today = "2026-10-20";
    let p = create_task(&c, tp(json!({"groupId": a, "title": "p"}))).unwrap().id;
    create_task_on(&c, tp(json!({"parentId": p, "title": "k", "doneOn": "2026-10-02"})), today).unwrap();
    create_task_on(&c, tp(json!({"groupId": a, "title": "now"})), today).map(|t| set_done(&c, t.id, true)).unwrap().unwrap();
    let r = create_task_on(&c, tp(json!({"groupId": a, "title": "r", "taskType": "repeat", "repeatRule": "daily", "repeatTotal": 2})), "2026-10-01").unwrap().id;
    set_done_day(&c, r, true, Some("2026-10-03"), today).unwrap();
    set_done_day(&c, r, true, Some("2026-10-05"), today).unwrap();
    move_log(&c, logs(&c, r).unwrap()[0].id, "2026-10-06", today).unwrap();
    let g = create_task_on(&c, tp(json!({"groupId": a, "title": "g", "taskType": "progress", "target": 9})), today).unwrap().id;
    log_on(&c, g, "2026-10-04", 7, today).unwrap();
    let all = |c: &Connection| -> Vec<String> {
        let mut st = c
            .prepare(
                "SELECT title || '|' || done || '|' || coalesce(done_at, '-') || '|' || coalesce(
                   (SELECT group_concat(day || '+' || amount || '@' || created_at) FROM (SELECT * FROM todo_logs WHERE task_id = t.id ORDER BY day, id)), '-')
                 FROM todo_tasks t ORDER BY title",
            )
            .unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.map(|x| x.unwrap()).collect()
    };
    let out = serde_json::to_value(export(&c).unwrap()).unwrap();
    let c2 = memory_db();
    replace_all(&c2, &serde_json::from_value(out.clone()).unwrap()).unwrap();
    assert_eq!(all(&c), all(&c2));
    assert!(all(&c).iter().any(|x| x.starts_with("r|1|2026-10-06T") && x.contains("2026-10-03+1@")), "{:?}", all(&c));
    assert_eq!(out, serde_json::to_value(export(&c2).unwrap()).unwrap());
}
