use super::*;
use crate::db::tests::memory_db;

#[test]
fn site_english_from_the_reply() {
    let reply = mock_reply(&format!("{MARK}{}", site_en(SITE_EN)), "标题：春天的散步\n正文：\n沿着河边走了一圈");
    assert_eq!(parse_site_english(&reply).unwrap(), SiteEnglish { title: Some("[Mock] 春天的散步".into()), summary: Some("A mock summary of this piece.".into()) });
    assert_eq!(parse_site_english("{\"title\": \"Big Fish\"}").unwrap().summary, None);
    assert!(parse_site_english("Sorry").is_err() && parse_site_english("{\"title\": \"\"}").is_err());
}

#[test]
fn replies_are_read_through_fences_and_chatter() {
    assert_eq!(json_in("好的：\n```json\n{\"a\": 1}\n```\n希望有用"), Some(serde_json::json!({ "a": 1 })));
    assert_eq!(json_in("[\"x\", \"y\"] 以上"), Some(serde_json::json!(["x", "y"])));
    assert_eq!(json_in("{不是 json} 然后 {\"b\": 2}"), Some(serde_json::json!({ "b": 2 })));
    assert_eq!(json_in("没有"), None);
    assert_eq!(clean_text("```\n改好的文字\n```"), "改好的文字");
    assert_eq!(clean_text("改好的：「今天很好。」"), "今天很好。");
    assert_eq!(clean_text("“他说「好」”"), "他说「好」");
    assert_eq!(clean_text("「一」和「二」"), "「一」和「二」"); // not one quoted block
}

#[test]
fn fills_keep_only_what_makes_sense() {
    let kinds = vec![(1, "虚构".to_string()), (2, "非虚构".to_string())];
    let w = parse_work("{\"creator\": \"弗兰克·赫伯特\", \"country\": \"美国\", \"kind\": \"虚构\"}", &kinds).unwrap();
    assert_eq!(w, WorkFill { creator: Some("弗兰克·赫伯特".into()), country: Some("美国".into()), kind_id: Some(1) });
    let w = parse_work("{\"creator\": \"\", \"country\": \"未知\", \"kind\": \"科幻\"}", &kinds).unwrap();
    assert_eq!(w, WorkFill::default());
    assert!(parse_work("我不知道", &kinds).is_err());
    let j = parse_job("{\"company\": \"字节跳动\", \"position\": \"产品经理\", \"location\": \"\"}").unwrap();
    assert_eq!((j.company.as_deref(), j.position.as_deref(), j.location), (Some("字节跳动"), Some("产品经理"), None));
    let l = parse_list("[\"1. 查资料\", \"写提纲\", \"写提纲\", \"已经有的\", {\"title\": \"交稿\"}]", 8, &["已经有的".into()]).unwrap();
    assert_eq!(l, ["查资料", "写提纲", "交稿"]);
    // what Qwen3.5 9B wrote once: one bracketed item per line
    assert_eq!(parse_list("[确定选题]\n[收集资料]\n\n- 写初稿", 8, &[]).unwrap(), ["确定选题", "收集资料", "写初稿"]);
    assert!(parse_list("[]", 8, &[]).is_err());
    let items = parse_items("[{\"name\": \"护照\", \"kind\": \"重要物品\"}, {\"name\": \"牙刷\", \"kind\": \"护理\"}, \"雨伞\", {\"name\": \"雨伞\"}]", &[(5, "重要物品".into())], &["牙刷".into()]).unwrap();
    assert_eq!(items, [ItemIdea { name: "护照".into(), kind_id: Some(5) }, ItemIdea { name: "雨伞".into(), kind_id: None }]);
}

#[test]
fn the_mock_model_answers_every_help() {
    let ask = |system: &str, user: &str| mock_reply(&format!("{MARK}{system}"), user);
    assert_eq!(clean_text(&ask(POLISH, "这次的要求：通顺\n\n原文：\n很好")), "非常好（模拟润色）");
    let kinds = vec![(1, "虚构".to_string())];
    assert_eq!(parse_work(&ask(&work_prompt(WORK_BOOKS, "books", &["虚构".into()]), "名称：沙丘"), &kinds).unwrap().kind_id, Some(1));
    assert_eq!(parse_job(&ask(&job_prompt(JOB), "招聘")).unwrap().company.as_deref(), Some("模拟公司"));
    assert_eq!(parse_list(&ask(&split_prompt(SPLIT), "任务：写论文"), 8, &[]).unwrap().len(), 3);
    let c = memory_db();
    let places = TaskPlaces::of(&c).unwrap();
    let note = "周末要做的 #生活\n- 交水电费\n- 给房东打电话：问续租\n- 每天背单词";
    let todos = parse_note_tasks(&ask(&note_tasks_prompt(NOTE_TASKS), &format!("笔记（记于 2026-10-10）：\n{note}\n\n已经转成的待办：交水电费")), &places, note, &["交水电费".into()]).unwrap();
    assert_eq!(todos.iter().map(|t| t.title.as_deref().unwrap()).collect::<Vec<_>>(), ["周末要做的 #生活", "给房东打电话", "每天背单词"]);
    assert_eq!((todos[1].note.as_deref(), todos[2].task_type.as_deref(), todos[2].rule.as_deref()), (Some("问续租"), Some("checkin"), Some("daily")));
    let items = parse_items(&ask(&trip_prompt(TRIP, &["随身".into()]), "出行：东京"), &[(9, "随身".into())], &[]).unwrap();
    assert_eq!((items.len(), items[0].kind_id), (3, Some(9)));
}

/// Every help on a real cloud model. Opt-in:
///   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_SERVICE=…] [POMELO_CLOUD_MODEL=…] cargo test real_assist -- --ignored --nocapture
#[test]
#[ignore]
fn real_assist() {
    let Some(route) = crate::youzi::chat::tests::cloud_route(Level::on()) else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    let run = |label: &str, system: &str, user: &str| {
        let t = std::time::Instant::now();
        let out = tauri::async_runtime::block_on(ask(&route, &Level::on(), system, user, 1024)).unwrap();
        println!("\n===== {label} ({:.1}s)\n{out}", t.elapsed().as_secs_f64());
        out
    };
    let text = "今天开会讨论了很多东西，但是其实没有什么结论，大家都在说自己的想法，下次要早点准备一下资料，不然又浪费时间";
    println!("--> {}", clean_text(&run("润色：更简洁", POLISH, &format!("这次的要求：更简洁\n\n原文：\n{text}"))));
    println!("--> {}", clean_text(&run("润色：默认", POLISH, &format!("这次的要求：改得更通顺、自然，意思不变\n\n原文：\n{text}"))));
    let books: Vec<(i64, String)> = ["虚构", "非虚构", "漫画", "其他"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
    let names: Vec<String> = books.iter().map(|b| b.1.clone()).collect();
    println!("--> {:?}", parse_work(&run("书：沙丘", &work_prompt(WORK_BOOKS, "books", &names), "名称：沙丘"), &books));
    println!("--> {:?}", parse_work(&run("书：人类简史", &work_prompt(WORK_BOOKS, "books", &names), "名称：人类简史"), &books));
    let films: Vec<(i64, String)> = ["电影", "剧集", "动漫"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
    println!("--> {:?}", parse_work(&run("影：星际穿越", &work_prompt(WORK_FILMS, "films", &films.iter().map(|b| b.1.clone()).collect::<Vec<_>>()), "名称：星际穿越"), &films));
    let jd = "【字节跳动】产品经理-抖音电商（北京/上海）\n岗位职责：\n1. 负责抖音电商商家端产品规划\n2. 分析用户需求，推动产品迭代\n任职要求：本科及以上，2027 届毕业生";
    println!("--> {:?}", parse_job(&run("JD", &job_prompt(JOB), jd)));
    println!("--> {:?}", parse_list(&run("拆子任务", &split_prompt(SPLIT), "任务：写毕业论文开题报告\n内容：下周五前交给导师，要有研究背景、方法和时间安排\n截止：2026-10-23"), 8, &[]));
    let packing: Vec<(i64, String)> = ["重要物品", "随身", "护理", "兴趣"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
    println!(
        "--> {:?}",
        parse_items(
            &run("出门漏带", &trip_prompt(TRIP, &packing.iter().map(|b| b.1.clone()).collect::<Vec<_>>()), "出行：东京五天\n出发：2026-11-01（今天 2026-10-12）\n这次的清单：身份证、手机、充电器、牙刷、换洗衣服\n模板和以前的出行里有、这次没有的：护照（2 次）、转换插头（2 次）、画本（1 次）"),
            &packing,
            &["身份证".into(), "手机".into(), "充电器".into(), "牙刷".into(), "换洗衣服".into()]
        )
    );
}

#[test]
fn helpers_follow_their_profile_and_cloud_rules_hold() {
    use crate::paths::DataPaths;
    let dir = crate::db::tests::temp_dir("youzi-assist");
    let p = Youzi::init(&DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    // 填 follows 柚子现在选的 (Flash Max), 写 is Sonnet 写作 until changed
    p.keys.save(super::super::cloud::Service::DeepSeek.code(), "x").unwrap();
    p.keys.save(super::super::cloud::Service::Anthropic.code(), "x").unwrap();
    assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Fill)).unwrap().model, "cloud:deepseek-flash");
    assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Write)).unwrap().name, "Sonnet 写作");
    // one deleted since goes back to 柚子现在选的; "" is 柚子现在选的
    p.with_db(|c| pref_set(c, Helper::Write.key(), &"profile:gone".to_string())).unwrap();
    assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Write)).unwrap().name, "Flash Max");
    p.with_db(|c| pref_set(c, Helper::Write.key(), &String::new())).unwrap();
    assert_eq!(p.with_db(|c| Ok(model_choice(c, Helper::Write))).unwrap(), None);
    let cloud = tauri::async_runtime::block_on(route(&p, Helper::Fill)).unwrap();
    assert!(check(&p, &cloud, "finance").is_ok()); // 收支 goes by default
    p.with_db(|c| data::set_cloud(c, data::FIN_FLOW, false, &[])).unwrap();
    assert_eq!(check(&p, &cloud, "finance").unwrap_err(), "钱来钱往 · 收支不发给云端。");
    assert!(check(&p, &cloud, "jobs").is_ok());
    assert!(check(&p, &cloud, "vault").is_err());
}

/// 见字如面 on the mock model: 润色 a passage, 续写 at the caret; a locked article or one in the trash never.
#[test]
fn articles_are_polished_and_continued_but_never_locked_ones() {
    use crate::modules::articles;
    let dir = crate::db::tests::temp_dir("youzi-article-assist");
    let st = AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
    st.youzi.keys.save(super::super::cloud::Service::Anthropic.code(), "x").unwrap(); // 写: Sonnet 写作
    let make = |content: &str| st.with_db(|c| Ok(articles::create(c, serde_json::from_value(serde_json::json!({ "content": content })).unwrap())?.id)).unwrap();
    let id = make("# 东京的第三天\n早上很早就醒了。");
    let run = |id: i64, mode: &str, text: &str, after: Option<&str>| tauri::async_runtime::block_on(article_assist_on(&st, id, mode, text, after, None));
    assert_eq!(run(id, "polish", "早上很早就醒了。", None).unwrap(), AssistOut { text: "早上非常早就醒了。（模拟润色）".into() });
    assert_eq!(run(id, "continue", "# 东京的第三天\n早上很早就醒了。", Some("")).unwrap().text, "接着写下去的一段。（模拟续写）");
    assert_eq!(tauri::async_runtime::block_on(article_assist_on(&st, id, "polish", "很好", None, Some("更口语"))).unwrap().text, "非常好（模拟润色）");
    assert!(run(id, "polish", "  ", None).unwrap_err().contains("没有可以润色"));
    assert!(run(id, "continue", " ", Some(" ")).is_err());
    assert!(run(id, "rewrite", "x", None).is_err());
    // locked / in the trash: refused before any model
    st.with_db(|c| articles::set_locked(c, id, true, &crate::modules::vault::test_key()).map(|_| ())).unwrap();
    assert!(run(id, "polish", "早上", None).unwrap_err().contains("加密"));
    let gone = make("扔掉的");
    st.with_db(|c| articles::trash(c, gone)).unwrap();
    assert!(run(gone, "continue", "扔掉的", None).unwrap_err().contains("废纸篓"));
    assert!(run(9999, "polish", "x", None).is_err());
}

const TODAY: &str = "2026-10-12";

/// One sentence through the mock model, read back like the command does.
fn quick(c: &rusqlite::Connection, module: &str, sentence: &str) -> QuickFill {
    let (fields, read) = quick_fields(c, module, TODAY, false).unwrap();
    let system = format!("{MARK}{}\n{}\n{fields}", quick_prompt(QUICK, false), calendar(TODAY));
    let mut f = read(&json_in(&mock_reply(&system, sentence)).unwrap(), sentence);
    fix_dates(module, &mut f, sentence, TODAY);
    f
}

/// 一句话改好 through the mock model, on the record's text.
fn change(c: &rusqlite::Connection, module: &str, id: i64, sentence: &str) -> QuickFill {
    let (fields, read) = quick_fields(c, module, TODAY, true).unwrap();
    let (_, now, _) = data::record_text(c, TODAY, &data::PageRef { kind: record_kind(module).unwrap().into(), id }).unwrap();
    let system = format!("{MARK}{}\n{}\n{fields}\n\n现在的样子：\n{now}", quick_prompt(QUICK_EDIT, true), calendar(TODAY));
    let mut f = read(&json_in(&mock_reply(&system, sentence)).unwrap(), sentence);
    fix_dates(module, &mut f, sentence, TODAY);
    f
}

#[test]
fn date_words_are_read_from_today() {
    let d = |s: &str| date_in(s, TODAY);
    assert_eq!(d("下周五前交开题报告").as_deref(), Some("2026-10-23"));
    assert_eq!(d("这周五交").as_deref(), Some("2026-10-16"));
    assert_eq!(d("周日去爬山").as_deref(), Some("2026-10-18"));
    assert_eq!(d("上周三面试了").as_deref(), Some("2026-10-07"));
    assert_eq!(d("下个星期一开会").as_deref(), Some("2026-10-19"));
    assert_eq!(d("下下周二").as_deref(), Some("2026-10-27"));
    assert_eq!(d("大后天出发").as_deref(), Some("2026-10-15"));
    assert_eq!(d("昨天打车 28").as_deref(), Some("2026-10-11"));
    assert_eq!(d("11月3日去东京").as_deref(), Some("2026-11-03"));
    assert_eq!(d("20号交房租").as_deref(), Some("2026-10-20"));
    assert_eq!(d("午饭 35 新币"), None); // a number isn't a date
    assert_eq!(d("从明天到下周五"), None); // two dates: the model decides
    assert_eq!(d("2月30号"), None);
}

#[test]
fn the_calendar_names_the_days() {
    let cal = calendar(TODAY);
    assert!(cal.starts_with("今天是 2026-10-12（周一），昨天 2026-10-11，明天 2026-10-13，后天 2026-10-14。这周一 2026-10-12、"), "{cal}");
    assert!(cal.contains("下周一 2026-10-19、下周二 2026-10-20、下周三 2026-10-21、下周四 2026-10-22、下周五 2026-10-23、下周六 2026-10-24、下周日 2026-10-25。"), "{cal}");
    assert!(cal.contains("上周三 2026-10-07"), "{cal}");
}

#[test]
fn one_sentence_fills_each_new_panel() {
    let c = memory_db();
    let id = |module: &str, name: &str| kinds::list(&c, module).unwrap().into_iter().find(|k| k.name == name).unwrap().id;
    // 收支
    let f = quick(&c, "finance", "午饭 35 新币");
    assert_eq!((f.flow.as_deref(), f.amount, f.currency.as_deref(), f.day.as_deref(), f.kind_id, f.note.as_deref()), (Some("out"), Some(3500), Some("SGD"), Some(TODAY), Some(id("fin_out", "餐饮")), Some("午饭")));
    // 任务: 下周五 from the calendar; a 分组 the sentence doesn't name stays out
    let g = todo::create_group(&c, "🖥️ 学业").unwrap().id;
    let f = quick(&c, "todo", "下周五前交开题报告");
    assert_eq!((f.title.as_deref(), f.due_date.as_deref(), f.group_id), (Some("交开题报告"), Some("2026-10-23"), None));
    let f = quick(&c, "todo", "下周五前交学业报告");
    assert_eq!(f.group_id, Some(g));
    // 投递: 渠道 and 状态 by name, the step today
    let f = quick(&c, "jobs", "投了某公司的产品经理，北京，内推");
    let applied = crate::modules::jobs::statuses(&c).unwrap().into_iter().find(|s| s.name == "已投递").unwrap().id;
    assert_eq!((f.company.as_deref(), f.position.as_deref(), f.location.as_deref()), (Some("某公司"), Some("产品经理"), Some("北京")));
    assert_eq!((f.kind_id, f.status_id, f.day.as_deref()), (Some(id("job_channel", "内推")), Some(applied), Some(TODAY)));
    // 书影: done without a year → this year
    let f = quick(&c, "films", "看完了沙丘，四星");
    assert_eq!((f.title.as_deref(), f.status.as_deref(), f.rating, f.finished_year.as_deref()), (Some("沙丘"), Some("done"), Some(4), Some("2026")));
    // 新出行: the template by name
    let tp = packing::create_template(&c, serde_json::from_value(serde_json::json!({ "name": "出国" })).unwrap()).unwrap().id;
    let f = quick(&c, "packing", "下周六去东京五天");
    assert_eq!((f.name.as_deref(), f.depart_on.as_deref(), f.template_id), (Some("东京五天"), Some("2026-10-24"), Some(tp)));
    assert!(quick_fields(&c, "notes", TODAY, false).is_err());
    // more of a card: a task's 内容, 打卡 and its rule, its link; a 退款
    let f = quick(&c, "todo", "每天打卡背单词：先背 20 个 https://example.com/words");
    assert_eq!((f.title.as_deref(), f.note.as_deref(), f.task_type.as_deref(), f.rule.as_deref(), f.link.as_deref()), (Some("打卡背单词"), Some("先背 20 个"), Some("checkin"), Some("daily"), Some("https://example.com/words")));
    assert_eq!(quick(&c, "finance", "退款 35").refund, Some(true));
    let f = quick(&c, "jobs", "投了某公司的运营：JD 写着要会剪辑");
    assert_eq!(f.note.as_deref(), Some("JD 写着要会剪辑"));
}

#[test]
fn one_sentence_changes_an_open_record() {
    let c = memory_db();
    let g = todo::create_group(&c, "生活").unwrap().id;
    let t = todo::create_task_on(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "title": "交房租", "dueDate": "2026-10-14", "link": "https://example.com/pay" })).unwrap(), TODAY).unwrap().id;
    // only what the sentence says; nothing defaults
    let f = change(&c, "todo", t, "改到下周五，内容：记得要收据");
    assert_eq!((f.title, f.due_date.as_deref(), f.note.as_deref(), f.group_id, f.clear.len()), (None, Some("2026-10-23"), Some("记得要收据"), None, 0));
    assert_eq!(change(&c, "todo", t, "不要链接了").clear, ["link"]);
    let e = crate::modules::finance::create_entry(&c, serde_json::from_value(serde_json::json!({ "flow": "out", "amount": 3500, "currency": "SGD", "day": "2026-10-01" })).unwrap()).unwrap().id;
    let f = change(&c, "finance", e, "其实是 42");
    assert_eq!((f.amount, f.flow, f.day, f.currency), (Some(4200), None, None, None));
    // a key the module can't empty is dropped; a rule alone keeps the type when editing
    let (_, read) = quick_fields(&c, "todo", TODAY, true).unwrap();
    let f = read(&serde_json::json!({ "clear": ["title", "link"], "rule": "weekly:1" }), "");
    assert_eq!((f.clear, f.task_type, f.rule.as_deref()), (vec!["link".to_string()], None, Some("weekly:1")));
    let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
    let f = read(&serde_json::json!({ "rule": "every:3d", "times": "5", "link": "https://made.up/x" }), "每三天一次，五次");
    assert_eq!((f.task_type.as_deref(), f.repeat_total, f.link, f.clear.len()), (Some("repeat"), Some(5), None, 0)); // a link not in the sentence: made up
    let f = read(&serde_json::json!({ "type": "打卡", "rule": "monthly:1" }), "");
    assert_eq!((f.task_type.as_deref(), f.rule), (Some("checkin"), None)); // a check-in: daily / weekly only
    let f = read(&serde_json::json!({ "type": "进度条", "target": 300.4, "unit": "页" }), "");
    assert_eq!((f.target, f.unit.as_deref()), (Some(300), Some("页")));
    assert!(read(&serde_json::json!({ "rule": "hourly" }), "").rule.is_none());
}

#[test]
fn filled_values_are_checked() {
    let c = memory_db();
    let (_, read) = quick_fields(&c, "finance", TODAY, false).unwrap();
    let f = read(&serde_json::json!({ "amount": "12.5", "currency": "港币", "day": "2026-02-30", "kind": "不存在", "flow": "支出" }), "");
    assert_eq!((f.amount, f.currency.as_deref(), f.day.as_deref(), f.kind_id), (Some(1250), Some("HKD"), Some(TODAY), None));
    for alias in ["日元", "日币", "円", "JPY", "yen"] {
        assert_eq!(read(&serde_json::json!({ "currency": alias }), "").currency.as_deref(), Some("JPY"));
    }
    assert_eq!(read(&serde_json::json!({ "amount": -3 }), "").amount, None);
    assert_eq!(read(&serde_json::json!({ "kind": "津贴" }), "").flow.as_deref(), Some("in")); // an income 分类 means income
    let (_, read) = quick_fields(&c, "books", TODAY, false).unwrap();
    let f = read(&serde_json::json!({ "title": "《沙丘》", "rating": 9, "year": "公元前", "status": "想读" }), "");
    assert_eq!((f.title.as_deref(), f.rating, f.finished_year, f.status.as_deref()), (Some("沙丘"), None, None, Some("todo")));
    assert_eq!(read(&serde_json::json!({ "status": "todo", "year": "2026" }), "").finished_year, None); // a year only once finished
    let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
    let f = read(&serde_json::json!({ "title": "x", "start_date": "2026-11-01", "due_date": "2026-10-20" }), "");
    assert_eq!((f.start_date, f.due_date.as_deref()), (None, Some("2026-10-20"))); // a start after the end is dropped
    let f = read(&serde_json::json!({ "title": "x", "start_date": "2026-10-13" }), "");
    assert_eq!((f.start_date, f.due_date.as_deref()), (None, Some("2026-10-13"))); // one day: the day it's due
    assert_eq!(read(&serde_json::json!({ "start_date": "2026-10-13", "due_date": "2026-10-13" }), "").start_date, None);
    let g = todo::create_group(&c, "学业").unwrap().id;
    let o = todo::create_goal(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": "毕业论文" })).unwrap()).unwrap().id;
    let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
    let guess = serde_json::json!({ "title": "x", "group": "学业", "goal": "毕业论文" });
    assert_eq!((read(&guess, "交开题报告").group_id, read(&guess, "交开题报告").goal_id), (None, None)); // guessed: not filled
    assert_eq!((read(&guess, "论文开题报告").group_id, read(&guess, "论文开题报告").goal_id), (Some(g), Some(o)));
    assert!(mentions("个人网站写首页", "📌 个人网站上线") && !mentions("背单词", "学日语"));
    assert_eq!(pick(Some("餐".into()), &[(1, "餐饮".into()), (2, "交通".into())]), Some(1));
    assert_eq!(pick(Some("其".into()), &[(1, "其他".into()), (2, "其它".into())]), None); // ambiguous
}

/// 一句话填好 on a real cloud model. Opt-in like real_assist:
///   POMELO_CLOUD_KEY_FILE=… cargo test real_quick -- --ignored --nocapture
#[test]
#[ignore]
fn real_quick() {
    let Some(route) = crate::youzi::chat::tests::cloud_route(Level::on()) else { return eprintln!("needs POMELO_CLOUD_KEY_FILE") };
    let c = memory_db();
    let g = todo::create_group(&c, "学业").unwrap().id;
    todo::create_group(&c, "个人项目").unwrap();
    todo::create_goal(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": "毕业论文" })).unwrap()).unwrap();
    for n in ["国内游 3～7 天", "出国", "周末短途"] {
        packing::create_template(&c, serde_json::from_value(serde_json::json!({ "name": n })).unwrap()).unwrap();
    }
    let cases = [
        ("finance", "午饭 35 新币"),
        ("finance", "昨天打车回家花了 28 块"),
        ("finance", "这个月奖学金到账 2000 新币"),
        ("todo", "下周五前交开题报告"),
        ("todo", "明天给导师发邮件约时间"),
        ("todo", "毕业论文这周四前改完第二章"),
        ("jobs", "投了字节跳动的产品经理，北京，内推"),
        ("jobs", "腾讯后台开发上周三面试了"),
        ("films", "看完了沙丘，四星"),
        ("books", "想读人类简史"),
        ("packing", "下周六去东京五天"),
    ];
    for (module, sentence) in cases {
        let (fields, read) = quick_fields(&c, module, TODAY, false).unwrap();
        let system = format!("{}\n{}\n{fields}", quick_prompt(QUICK, false), calendar(TODAY));
        let t = std::time::Instant::now();
        let reply = tauri::async_runtime::block_on(ask(&route, &Level::on(), &system, sentence, 512)).unwrap();
        let got = json_in(&reply).filter(Value::is_object).map(|v| {
            let mut f = read(&v, sentence);
            fix_dates(module, &mut f, sentence, TODAY);
            f
        });
        println!("\n== {module}: {sentence} ({:.1}s)\n{}\n--> {got:?}", t.elapsed().as_secs_f64(), reply.trim());
    }
}

#[test]
fn picked_subtasks_and_items_are_added_in_one_go() {
    let c = memory_db();
    let today = todo::today(&c).unwrap();
    let g = todo::create_group(&c, "学习").unwrap().id;
    let parent = todo::create_task_on(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "title": "写论文" })).unwrap(), &today).unwrap().id;
    let made = todo::create_subtasks(&c, parent, &["查资料".into(), "写提纲".into()], &today).unwrap();
    assert!(made.iter().all(|t| t.parent_id == Some(parent)));
    let kids: Vec<String> = todo::tasks(&c, Some(g), None).unwrap().into_iter().filter(|t| t.parent_id == Some(parent)).map(|t| t.title).collect();
    assert_eq!(kids, ["查资料", "写提纲"]);
    assert!(todo::create_subtasks(&c, parent, &[], &today).is_err());
    // a bad one stops the whole step
    assert!(todo::create_subtasks(&c, parent, &["好的".into(), "  ".into()], &today).is_err());
    assert_eq!(todo::tasks(&c, Some(g), None).unwrap().len(), 3);

    let trip = packing::create_trip(&c, serde_json::from_value(serde_json::json!({ "name": "东京" })).unwrap(), None).unwrap().id;
    let items: Vec<packing::ItemPatch> = ["充电宝", "雨伞"].iter().map(|n| serde_json::from_value(serde_json::json!({ "name": n })).unwrap()).collect();
    assert_eq!(packing::create_items(&c, packing::List::Trip, trip, items).unwrap().len(), 2);
    assert_eq!(packing::items(&c, packing::List::Trip, trip).unwrap().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["充电宝", "雨伞"]);
}
