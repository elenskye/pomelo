use super::*;
use crate::youzi::yearly::tests::{seeded_for_atlas, sink};

#[test]
fn snapshot_and_scenes_after_the_letter() {
    let mut s = sink(seeded_for_atlas(), Target::Mock { thinking: false, bill: None });
    let target = s.target.clone();
    tauri::async_runtime::block_on(crate::youzi::yearly::compose(&mut s, &target, ("local:x", "X"), 32_768, false, None, &Access::default(), "2026", "2026-10-12", "", "写我这一年")).unwrap();
    let (snap, scenes, error): (String, Option<String>, Option<String>) =
        s.youzi.query_row("SELECT snapshot, scenes, error FROM year_atlas WHERE year = '2026'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(error, None);
    let snap: Snapshot = serde_json::from_str(&snap).unwrap();
    assert_eq!(snap.until.as_deref(), Some("2026-10-12"));
    // what each scene can draw on
    let keys = |kind: &str| snap.records.iter().filter(|r| r.kind == kind).map(|r| r.text.as_str()).collect::<Vec<_>>();
    assert_eq!(keys("goal"), ["学会游泳"]);
    assert_eq!(keys("trip"), ["东京看樱花"]);
    assert_eq!(keys("book"), ["《三体》"]);
    assert_eq!(keys("day"), ["在一起（第 2 周年）", "妈妈生日（58 岁）"]); // by date; not December's (after the day), not the monthly one
    assert_eq!(snap.echo.len(), 1);
    assert_eq!(snap.echo[0].day, "03-10");
    assert!(snap.numbers.iter().any(|n| n.label == "笔记" && n.n == 3 && n.last == Some(1)));
    assert!(snap.heat.iter().any(|h| h.day == "2026-03-02" && h.all >= 2)); // a task done + a check-in
    assert_eq!(snap.money.as_ref().map(|m| m.spent.len()), Some(1));
    assert!(snap.offered.contains(&"money".to_string()) && !snap.offered.contains(&"jobs".to_string()));
    let scenes: Vec<Scene> = serde_json::from_str(&scenes.unwrap()).unwrap();
    assert_eq!(scenes.first().map(|x| x.key.as_str()), Some("prologue"));
    assert_eq!(scenes.last().map(|x| x.key.as_str()), Some("finale"));
    let echo = scenes.iter().find(|x| x.key == "echo").unwrap();
    assert_eq!(echo.refs.len(), 2);
    // the letter's reading of money and 来日方长
    assert!(s.request.1.contains("【钱来钱往 · 收支】") && s.request.1.contains("【来日方长 · 这一年的重要日子】"), "{}", s.request.1);
    assert!(!s.request.1.contains("十二月的生日"));
}

#[test]
fn games_and_made_modules_get_their_pages() {
    let c = seeded_for_atlas();
    c.execute_batch(
        r#"INSERT INTO games (title, status, rating, finished_year, platform_id) VALUES ('雾港侦探', 'done', 5, '2025', (SELECT id FROM kinds WHERE module = 'game_platform' AND name = 'Switch')), ('纸飞机邮差', 'done', 4, '2026', NULL), ('想玩的', 'todo', NULL, NULL, NULL), ('去年的', 'done', 3, '2025', NULL);
             INSERT INTO game_replays (game_id, year, rating, sort_order) VALUES (1, '2026', 4, 1);
             INSERT INTO custom_modules (template, name, icon) VALUES ('list', '咖啡馆', 'coffee'), ('progress', '日语', 'graduation-cap'), ('list', '空的', 'shapes');
             INSERT INTO list_fields (module_id, name, type, options, sort_order) VALUES (1, '区域', 'select', '["江边","老城"]', 1), (1, '备注', 'longtext', '[]', 2);
             INSERT INTO list_items (module_id, name, data, sort_order, created_at) VALUES (1, '江边的小窗', '{"1":"江边","2":"可颂值得为它早起。"}', 1, '2026-03-02T02:00:00.000Z'), (1, '老城一号', '{"1":"老城"}', 2, '2026-05-02T02:00:00.000Z'), (1, '去年那家', '{}', 3, '2025-04-02T02:00:00.000Z');
             INSERT INTO progress_courses (module_id, name, sort_order) VALUES (2, '初级 1', 1);
             INSERT INTO progress_lessons (course_id, title, status, finished_month, note, sort_order) VALUES (1, '第 1 课', 'done', '2026-02', '第一次听懂了。', 1), (1, '第 2 课', 'done', '2026-06', NULL, 2);
             INSERT INTO settings (key, value) VALUES ('ui.module_look', '{"progress/2":{"mark":"translate"}}');"#,
    )
    .unwrap();
    let mut s = sink(c, Target::Mock { thinking: false, bill: None });
    let target = s.target.clone();
    tauri::async_runtime::block_on(crate::youzi::yearly::compose(&mut s, &target, ("local:x", "X"), 32_768, false, None, &Access::default(), "2026", "2026-10-12", "", "写我这一年")).unwrap();
    let (snap, scenes): (String, String) = s.youzi.query_row("SELECT snapshot, scenes FROM year_atlas WHERE year = '2026'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let snap: Snapshot = serde_json::from_str(&snap).unwrap();
    // 玩物有志: the first time this year, or again (a 周目) this year; last year's count
    assert_eq!(snap.games.iter().map(|g| (g.title.as_str(), g.runs, g.rating, g.platform.as_deref())).collect::<Vec<_>>(), [("雾港侦探", 2, Some(5), Some("Switch")), ("纸飞机邮差", 1, Some(4), None)]);
    assert_eq!(snap.games_last, Some(2));
    assert!(snap.offered.contains(&"games".to_string()));
    // the made modules with something this year, each with its sticker (picked, else its icon's) and its default layout
    let made: Vec<(&str, i64, i64, &str, &str)> = snap.made.iter().map(|m| (m.year.key.as_str(), m.year.n, m.year.last, m.mark.as_str(), m.plan.layout.as_str())).collect();
    assert_eq!(made, [("list/1", 2, 1, "coffee", "list"), ("progress/2", 2, 0, "translate", "hero")]);
    assert_eq!(snap.made[0].year.quotes[0].text, "可颂值得为它早起。");
    assert_eq!(snap.made[1].year.courses[0].finished.as_deref(), Some("2026-06"));
    assert!(snap.offered.ends_with(&["list/1".to_string(), "progress/2".to_string()]));
    assert!(snap.records.iter().any(|r| r.key == "list/1:1" && r.kind == "made"));
    // the letter reads them too
    assert!(s.request.1.contains("【玩物有志 · 这一年通关 2 个】（去年 2 个）\n- 《雾港侦探》（Switch，5 星，二周目）"), "{}", s.request.1);
    assert!(s.request.1.contains("【五花八门 · 咖啡馆】这一年记了 2 条（去年 1 条）") && s.request.1.contains("【循序渐进 · 日语】这一年学完 2 课节"), "{}", s.request.1);
    // the mock lays out both (a third would be skipped); their pages come after the scenes
    let scenes: Vec<Scene> = serde_json::from_str(&scenes).unwrap();
    let pages: Vec<(&str, &str)> = scenes.iter().filter_map(|x| x.plan.as_ref().map(|p| (x.key.as_str(), p.layout.as_str()))).collect();
    assert_eq!(pages, [("list/1", "pair"), ("progress/2", "hero")]);
    assert!(scenes.iter().any(|x| x.key == "games"));
}

#[test]
fn articles_grow_the_tree_and_moments_copy_their_lines() {
    let c = seeded_for_atlas();
    c.execute_batch(
        "INSERT INTO articles (id, title, content, created_at) VALUES
               (1, '东京的第三天', '东京的第三天\n#旅行/东京 #生活\n旅行的意义，是把日常换一个地方过。后来下雨了。', '2026-03-18T04:00:00.000Z'),
               (2, '海边', '海边\n#旅行/海边\n风很大。', '2026-03-20T04:00:00.000Z'),
               (3, '随手', '随手\n没有标签的一篇', '2026-06-02T04:00:00.000Z'),
               (4, '去年的', '去年的\n#旅行', '2025-02-01T04:00:00.000Z'),
               (5, '扔掉的', '扔掉的\n#旅行', '2026-04-01T04:00:00.000Z');
             UPDATE articles SET trashed_at = '2026-04-02T00:00:00.000Z' WHERE id = 5;
             INSERT INTO articles (id, title, content, sealed, created_at) VALUES (6, '锁着的', '', x'00', '2026-05-01T04:00:00.000Z');
             INSERT INTO article_tags (article_id, tag) VALUES (1, '旅行/东京'), (1, '生活'), (2, '旅行/海边'), (4, '旅行'), (5, '旅行'), (6, '旅行');",
    )
    .unwrap();
    let mut s = sink(c, Target::Mock { thinking: false, bill: None });
    let target = s.target.clone();
    tauri::async_runtime::block_on(crate::youzi::yearly::compose(&mut s, &target, ("local:x", "X"), 32_768, false, None, &Access::default(), "2026", "2026-10-12", "", "写我这一年")).unwrap();
    let (snap, scenes): (String, String) = s.youzi.query_row("SELECT snapshot, scenes FROM year_atlas WHERE year = '2026'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let snap: Snapshot = serde_json::from_str(&snap).unwrap();
    // readable ones only (not the trash, not locked); last year up to the same day; tags by their first part
    let w = snap.writing.clone().unwrap();
    assert_eq!((w.n, w.untagged, w.last.as_ref().map(|l| l.n)), (3, 1, Some(1)));
    assert_eq!(&w.months[2..6], [2, 0, 0, 1]);
    assert_eq!(w.tags.iter().map(|t| (t.name.as_str(), t.n, t.kids.iter().map(|k| k.name.as_str()).collect::<Vec<_>>())).collect::<Vec<_>>(), [("旅行", 2, vec!["东京", "海边"]), ("生活", 1, vec![])]);
    assert!(snap.records.iter().any(|r| r.key == "article:1" && r.kind == "article" && r.text == "东京的第三天" && r.tags == ["旅行/东京", "生活"]));
    assert!(snap.texts.is_empty(), "the articles' text isn't saved");
    let offered: Vec<&str> = snap.offered.iter().map(String::as_str).collect();
    assert_eq!(&offered[..4], ["prologue", "days", "writing", "writing-moments"]);
    // the mock gave no lines to copy, so each gets its first sentence
    let scenes: Vec<Scene> = serde_json::from_str(&scenes).unwrap();
    assert!(scenes.iter().any(|x| x.key == "writing" && x.lines.is_empty()));
    let moments = scenes.iter().find(|x| x.key == "writing-moments").unwrap();
    // the tags' line isn't a sentence
    assert_eq!(moments.quotes.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(), ["旅行的意义，是把日常换一个地方过。", "风很大。", "没有标签的一篇"]);
}

#[test]
fn moments_keep_a_copied_line_only_when_it_is_really_there() {
    let mut snap = Snapshot { year: "2026".into(), offered: vec!["writing".into(), "writing-moments".into(), "finale".into()], ..Default::default() };
    for (id, title) in [(1, "东京的第三天"), (2, "海边")] {
        snap.records.push(Record { key: format!("article:{id}"), kind: "article".into(), day: Some("2026-03-18".into()), text: title.into(), tags: vec![] });
    }
    snap.texts.insert("article:1".into(), "东京的第三天\n#旅行 #生活\n旅行的意义，是把日常\n换一个地方过。".into());
    snap.texts.insert("article:2".into(), "海边\n风很大。浪也大。".into());
    let reply = r#"{"scenes":[{"key":"writing-moments","lines":["一年写下来，","你比自己想的更会看见平常的日子。","这一句太长了会被丢掉，因为附言最多六十个字，再多就放不下了，所以这里再多写几个字凑一凑长度吧。"],"refs":["article:1","2","note:9"],"quotes":{"1":"「旅行的意义，是把日常换一个地方过。」","article:2":"浪很小。"}},{"key":"finale","lines":["见字如面。"]}]}"#;
    // the model sees the start of each (the tags' line and the title left out)
    assert!(messages(&snap, &Facts::default(), "信", 1)[1].content.contains("- article:1（2026 年 3 月 18 日）《东京的第三天》：旅行的意义，是把日常 换一个地方过。\n"));
    let scenes = parse(reply, &snap).unwrap();
    assert_eq!(scenes.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["writing", "writing-moments", "finale"]);
    let m = &scenes[1];
    assert_eq!(m.refs, ["article:1"], "a bare number isn't a key; a note isn't an article");
    // copied across a line break, quotation marks dropped
    assert_eq!(m.quotes, [Quote { key: "article:1".into(), text: "旅行的意义，是把日常换一个地方过。".into() }]);
    assert_eq!(m.lines, ["一年写下来，你比自己想的更会看见平常的日子。"]);
    // a made-up line falls back to the first sentence
    let reply = r#"{"scenes":[{"key":"writing-moments","lines":[],"refs":["article:2"],"quotes":[{"key":"article:2","text":"浪很小。"}]},{"key":"finale","lines":["见字如面。"]}]}"#;
    assert_eq!(parse(reply, &snap).unwrap()[1].quotes[0].text, "风很大。");
    // nothing told but the numbers: not a reply
    assert!(parse(r#"{"scenes":[{"key":"writing","lines":["……"]}]}"#, &snap).is_err());
}

#[test]
fn hidden_and_cloud_refused_parts_stay_out() {
    let mut s = sink(seeded_for_atlas(), Target::Mock { thinking: false, bill: None });
    let target = s.target.clone();
    let access = Access { hidden: vec!["days".into()], cloud: true, cloud_allowed: ["notes", "todo", "books", "films", "drawing", "packing", "jobs", "days", data::FIN_FLOW].map(String::from).to_vec(), made: vec![] };
    tauri::async_runtime::block_on(crate::youzi::yearly::compose(&mut s, &target, ("local:x", "X"), 32_768, false, None, &access, "2026", "2026-10-12", "", "写")).unwrap();
    let snap: String = s.youzi.query_row("SELECT snapshot FROM year_atlas", [], |r| r.get(0)).unwrap();
    let snap: Snapshot = serde_json::from_str(&snap).unwrap();
    assert!(!snap.records.iter().any(|r| r.kind == "day"));
    let m = snap.money.unwrap();
    assert!(!m.spent.is_empty() && m.assets.is_none()); // 资产 isn't sent
    assert!(s.said.borrow().contains("钱来钱往 · 资产"), "{}", s.said.borrow());
}

#[test]
fn parse_keeps_only_what_the_snapshot_has() {
    let snap = Snapshot {
        year: "2026".into(),
        offered: ["prologue", "moments", "echo", "finale"].map(String::from).to_vec(),
        records: vec![
            rec("note", 1, Some("2026-03-10".into()), "今年".into()),
            rec("note", 2, Some("2025-03-10".into()), "去年".into()),
            rec("trip", 3, Some("2026-05-01".into()), "东京".into()),
            rec("goal", 4, Some("2026-02-01".into()), "游泳".into()),
        ],
        echo: vec![Echo { day: "03-10".into(), this: vec!["note:1".into()], last: vec!["note:2".into()] }],
        ..Default::default()
    };
    let reply = r#"好的：```json
{"scenes":[{"key":"finale","lines":["信"]},{"key":"moments","lines":["几件事"],"refs":["trip:3","note:1","goal:4","goal:4","x:9"]},{"key":"works","lines":["没给这一幕"]},{"key":"echo","lines":["回声"],"refs":["note:2","note:1"]},{"key":"prologue","lines":["开场"]}]}
```"#;
    let out = parse(reply, &snap).unwrap();
    assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["prologue", "moments", "echo", "finale"]); // the journey's order
    assert_eq!(out[1].refs, ["goal:4", "trip:3"]); // only moments' kinds, by date
    assert_eq!(out[2].refs, ["note:1", "note:2"]);
    assert!(parse("不是 JSON", &snap).is_err());
    assert!(parse(r#"{"scenes":[{"key":"works","lines":["x"]}]}"#, &snap).is_err());
}

#[test]
fn prologue_keeps_this_years_dated_records_by_date() {
    let snap = Snapshot {
        year: "2026".into(),
        offered: ["prologue", "finale"].map(String::from).to_vec(),
        records: vec![
            rec("note", 1, Some("2026-09-10".into()), "和她去看海".into()),
            rec("note", 2, Some("2025-03-10".into()), "去年".into()),
            rec("book", 3, None, "《书》".into()),
            rec("day", 4, Some("2026-02-14".into()), "在一起一周年".into()),
            rec("trip", 5, Some("2026-05-01".into()), "回家".into()),
            rec("goal", 6, Some("2026-06-01".into()), "跑完半马".into()),
            rec("talk", 7, Some("2026-07-01".into()), "睡不着".into()),
            rec("offer", 8, Some("2026-08-01".into()), "柚子科技".into()),
        ],
        ..Default::default()
    };
    let reply = r#"{"scenes":[{"key":"prologue","lines":["开场"],"refs":["note:1","note:2","book:3","day:4","note:1","trip:5","goal:6","talk:7","offer:8"]},{"key":"finale","lines":["再见"]}]}"#;
    let out = parse(reply, &snap).unwrap();
    // last year's note and the undated book go; at most five, then by date
    assert_eq!(out[0].refs, ["day:4", "trip:5", "goal:6", "talk:7", "note:1"]);
    let user = "【可以写的幕】\n- prologue 序章：x\n- finale 终章：x\n\n【可以引用的记录】\n- note:1（2026 年 9 月 10 日） 看海\n- day:4（2026 年 2 月 14 日） 一周年\n\n【刚写的信】\n信";
    let mock = parse(&mock_reply(user), &snap).unwrap();
    assert_eq!(mock[0].refs, ["day:4", "note:1"]);
}

#[test]
fn topics_get_a_known_kind_and_are_counted_here() {
    let talk = |id: i64, t: &str| rec("talk", id, Some("2026-04-01".into()), t.into());
    let snap = Snapshot {
        year: "2026".into(),
        offered: ["prologue", "talks", "finale"].map(String::from).to_vec(),
        records: vec![talk(1, "番茄炒蛋"), talk(2, "便当"), talk(3, "面试"), talk(4, "塔罗"), talk(5, "搬家"), rec("note", 9, Some("2026-04-02".into()), "笔记".into())],
        ..Default::default()
    };
    // an unknown kind → other; a note isn't a conversation; a conversation counts once; an empty topic goes;
    // the model's own count is ignored; the name is cut
    let reply = r#"{"scenes":[{"key":"prologue","lines":["开场"]},{"key":"talks","lines":["聊了不少"],"topics":[
            {"name":"塔罗","kind":"tarot","refs":["talk:4"],"n":99},
            {"name":"做饭","kind":"cook","refs":["talk:1","talk:2","note:9","talk:1"]},
            {"name":"求职和面试的那些事","kind":" work ","refs":["talk:3","talk:2"]},
            {"name":"空的","kind":"pet","refs":["talk:77"]}]},{"key":"finale","lines":["一","二","三","四","五"]}]}"#;
    let out = parse(reply, &snap).unwrap();
    let t = &out[1].topics;
    assert_eq!(t.iter().map(|x| (x.name.as_str(), x.kind.as_str(), x.n)).collect::<Vec<_>>(), [("做饭", "cook", 2), ("塔罗", "other", 1), ("求职和面试的", "work", 1)]);
    assert_eq!(t[0].refs, ["talk:1", "talk:2"]);
    assert_eq!(out[2].lines.len(), 4); // 终章 may say a little more
    assert!(out[2].topics.is_empty());
    // the mock model's topics come through the same check
    let user = "【可以写的幕】\n- prologue 序章：x\n- talks 和柚子聊的事：x\n- finale 终章：x\n\n【可以引用的记录】\n- talk:1（2026 年 4 月 1 日） 番茄炒蛋\n- talk:2（2026 年 4 月 1 日） 便当\n- talk:3（2026 年 4 月 1 日） 面试\n\n【刚写的信】\n信";
    let mock = parse(&mock_reply(user), &snap).unwrap();
    let topics = &mock.iter().find(|s| s.key == "talks").unwrap().topics;
    assert_eq!(topics.iter().map(|x| (x.kind.as_str(), x.n)).collect::<Vec<_>>(), [("cook", 1), ("other", 1), ("other", 1)]);
}

#[test]
fn replies_in_other_shapes_are_still_read() {
    let talk = |id: i64, t: &str| rec("talk", id, Some("2026-04-01".into()), t.into());
    let snap = Snapshot { year: "2026".into(), offered: ["prologue", "talks", "finale"].map(String::from).to_vec(), records: vec![talk(1, "面"), talk(2, "汤")], ..Default::default() };
    // words and a stray `{` around it, a code fence, a `"` inside a sentence, null refs, a line break inside a
    // string, a comma before the closing bracket
    let broken = "想了想 {先看看}\n```json\n{\"scenes\":[{\"key\":\"prologue\",\"lines\":[\"你说\"慢慢来\"，就真的慢下来了\"],\"refs\":null},{\"key\":\"finale\",\"lines\":\"第一句\n第二句\",}]}\n```\n就这些 }";
    let out = parse(broken, &snap).unwrap();
    assert_eq!(out[0].lines, ["你说\"慢慢来\"，就真的慢下来了"]);
    assert_eq!(out[1].lines, ["第一句", "第二句"]);
    // scenes by key (titles too), a sentence instead of a list, numbers for the conversations, other names
    let keyed = r#"{"序章":"开场","talks":{"lines":["聊了不少"],"topics":[{"topic":"吃的","type":"Cook","talks":[1,2]}]},"终章":["再见"]}"#;
    let out = parse(keyed, &snap).unwrap();
    assert_eq!(out.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["prologue", "talks", "finale"]);
    assert_eq!(out[1].topics, [Topic { name: "吃的".into(), kind: "cook".into(), n: 2, refs: vec!["talk:1".into(), "talk:2".into()] }]);
    // the list alone; 「“ ”」 around the strings
    assert_eq!(parse(r#"[{"key":"prologue","lines":["开场"]},{"key":"finale","lines":["再见"]}]"#, &snap).unwrap().len(), 2);
    assert_eq!(parse("{“scenes”:[{“key”:“prologue”,“lines”:[“开场”]},{“key”:“finale”,“lines”:[“再见”]}]}", &snap).unwrap()[1].lines, ["再见"]);
    for (reply, missing) in [(r#"[{"key":"prologue","lines":["开场"]}]"#, "终章"), (r#"[{"key":"finale","lines":["再见"]}]"#, "序章"), (r#"[{"key":"prologue","lines":[" "]},{"key":"finale","lines":["再见"]}]"#, "序章")] {
        assert!(read(reply, "stop", &snap).unwrap_err().0.contains(missing));
    }
    assert!(read(keyed, "length", &snap).is_err());
    // one scene alone, or a list of topics, isn't the scenes
    assert_eq!(parse(r#"{"key":"prologue","lines":["开场"]}"#, &snap).unwrap_err(), NOT_JSON);
    // why a reply gave nothing, as the user is told
    assert!(read("", "length", &snap).unwrap_err().0.contains("回复是空的，回复的长度都用在思考上了"));
    assert!(read(r#"{"scenes":[{"key":"prologue","lines":["开"#, "length", &snap).unwrap_err().0.contains("截断"));
    let (shown, hint) = read("我写不出来", "stop", &snap).unwrap_err();
    assert!(shown == format!("{NOT_JSON}，它回的开头是：我写不出来") && hint.contains("英文双引号"));
    assert!(read(keyed, "stop", &snap).is_ok());
}

#[test]
fn every_run_is_kept_and_only_deleted_by_id() {
    let c = crate::youzi::store::tests::memory_db();
    let snap = Snapshot { year: "2025".into(), ..Default::default() };
    let scenes = Ok(vec![Scene { key: "prologue".into(), lines: vec!["开场".into()], refs: vec![], topics: vec![], plan: None, quotes: vec![] }]);
    save(&c, None, &snap, "第一封", &scenes, ("cloud:x", "X")).unwrap();
    // the same year done again (补做) is one more row
    save(&c, None, &snap, "第二封", &Err("各幕没写成".into()), ("cloud:x", "X")).unwrap();
    // a row from before designs had names, in the old shapes (no topics, no weeks, no job stages)
    c.execute(
        "INSERT INTO year_atlas (year, letter, snapshot, scenes, model, model_name) VALUES ('2024', '旧的', ?1, ?2, 'local:x', 'X')",
        params![r#"{"year":"2024","until":null,"numbers":[],"extras":[],"heat":[],"habits":[{"title":"拉伸","days":3,"longest":2}],"money":null,"records":[],"echo":[],"offered":["prologue"]}"#, r#"[{"key":"prologue","lines":["旧"],"refs":[]}]"#],
    )
    .unwrap();
    let all = list(&c).unwrap();
    assert_eq!(all.iter().map(|e| (e.year.as_str(), e.scenes, e.design.as_str())).collect::<Vec<_>>(), [("2025", 0, DESIGN), ("2025", 1, DESIGN), ("2024", 1, FIRST_DESIGN)]);
    assert_eq!(all[0].error.as_deref(), Some("各幕没写成"));
    let old = get(&c, all[2].id).unwrap();
    assert_eq!(old.letter, "旧的");
    assert_eq!(old.snapshot.habits[0].weeks, Vec::<i64>::new());
    assert!(old.snapshot.job_stages.is_empty() && old.scenes.unwrap()[0].topics.is_empty());
    // the envelope: only in the new year's first week, the newest whole-year run of the year just ended
    assert_eq!(envelope(&c, "2026-01-03").unwrap(), Some((all[0].id, "2025".into())));
    assert_eq!(envelope(&c, "2026-01-08").unwrap(), None);
    assert_eq!(envelope(&c, "2027-01-01").unwrap(), None);
    delete(&c, all[1].id).unwrap();
    assert_eq!(list(&c).unwrap().len(), 2);
    assert!(delete(&c, all[1].id).is_err() && get(&c, all[1].id).is_err());
}

#[test]
fn weeks_and_job_stages_in_the_snapshot() {
    assert_eq!(weeks_of(&["2026-01-01".into(), "2026-01-07".into(), "2026-01-08".into(), "2026-12-31".into()])[..2], [2, 1]);
    assert_eq!(weeks_of(&["2026-12-31".into()])[52], 1);
    let mut s = sink(seeded_for_atlas(), Target::Mock { thinking: false, bill: None });
    let target = s.target.clone();
    tauri::async_runtime::block_on(crate::youzi::yearly::compose(&mut s, &target, ("local:x", "X"), 32_768, false, None, &Access::default(), "2026", "2026-10-12", "", "写")).unwrap();
    let full = get(&s.youzi, list(&s.youzi).unwrap()[0].id).unwrap();
    assert_eq!(full.design, DESIGN);
    for h in &full.snapshot.habits {
        assert_eq!(h.weeks.iter().sum::<i64>(), h.days);
        assert!(h.longest_from.is_some());
    }
    // what the page gets is camelCase, with the letter
    let json = serde_json::to_value(&full).unwrap();
    assert!(json["createdAt"].is_string() && json["snapshot"]["jobStages"].is_array() && json["letter"].is_string());
}
