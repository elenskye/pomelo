use super::*;
use crate::db::tests::memory_db;
use crate::modules::{finance, jobs};

pub const TODAY: &str = "2026-10-12"; // a Monday

fn from<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

fn sid(c: &Connection, name: &str) -> i64 {
    jobs::statuses(c).unwrap().into_iter().find(|s| s.name == name).unwrap().id
}

fn job(c: &Connection, company: &str, steps: &[(&str, &str)]) -> i64 {
    let steps: Vec<Value> = steps.iter().map(|(s, d)| json!({ "statusId": sid(c, s), "done": true, "doneOn": d })).collect();
    jobs::create_job(c, from(json!({ "company": company, "position": "产品经理", "steps": steps })), TODAY).unwrap().id
}

/// Four applications: one to follow up now, one due this week, one not yet, one at 面试.
pub fn seed_jobs(c: &Connection) -> [i64; 4] {
    [
        job(c, "甲公司", &[("已投递", "2026-09-20")]),
        job(c, "乙公司", &[("已投递", "2026-10-01")]),
        job(c, "丙公司", &[("已投递", "2026-10-10")]),
        job(c, "丁公司", &[("已投递", "2026-09-01"), ("面试", "2026-09-15")]),
    ]
}

pub fn seed_finance(c: &Connection) {
    let cmb = finance::create_account(c, from(json!({ "name": "招行", "currency": "CNY" }))).unwrap().id;
    let dbs = finance::create_account(c, from(json!({ "name": "DBS", "currency": "SGD" }))).unwrap().id;
    let bal = |id: i64, amount: i64| -> finance::BalanceInput { from(json!({ "accountId": id, "amount": amount })) };
    let rate = |r: f64| -> finance::RateInput { from(json!({ "currency": "SGD", "rate": r })) };
    finance::save_balances(c, "2026-05-01", &[bal(cmb, 100_000), bal(dbs, 10_000)], &[rate(5.3)]).unwrap();
    finance::save_balances(c, "2026-08-01", &[bal(cmb, 200_000)], &[]).unwrap();
    finance::save_balances(c, "2026-10-01", &[bal(cmb, 300_000), bal(dbs, 20_000)], &[rate(5.4)]).unwrap();
    let food = kinds::resolve(c, finance::OUT_KINDS, Some("餐饮")).unwrap();
    let home = kinds::resolve(c, finance::OUT_KINDS, Some("住房")).unwrap();
    for e in [
        json!({ "flow": "out", "amount": 3500, "currency": "CNY", "day": "2026-09-05", "kindId": food, "note": "午饭" }),
        json!({ "flow": "out", "amount": 120_000, "currency": "CNY", "day": "2026-09-10", "kindId": home, "note": "房租" }),
        json!({ "flow": "out", "amount": 7000, "currency": "CNY", "day": "2026-09-28", "endDay": "2026-10-04", "kindId": food }),
        json!({ "flow": "in", "amount": 50_000, "currency": "SGD", "day": "2026-09-15" }),
    ] {
        finance::create_entry(c, from(e)).unwrap();
    }
}

fn all() -> Access {
    Access::default()
}

fn ask(c: &Connection, access: &Access, tool: &str, args: Value) -> Answer {
    run(c, access, tool, &args.to_string(), TODAY, 4000)
}

#[test]
fn finance_goes_to_the_cloud_by_part() {
    let c = memory_db();
    let flow = Access { cloud: true, cloud_allowed: vec![FIN_FLOW.into()], ..all() };
    let a = ask(&c, &flow, "pomelo_finance", json!({ "view": "entries" }));
    assert_eq!((a.state, a.module.as_deref()), ("ok", Some(FIN_FLOW)));
    assert_eq!(ask(&c, &flow, "pomelo_finance", json!({ "view": "months" })).state, "ok");
    let a = ask(&c, &flow, "pomelo_finance", json!({ "view": "assets" }));
    assert_eq!((a.state, a.label.as_str()), ("blocked", "钱来钱往 · 资产 · 不发给云端，没看"));
    assert!(a.text.contains("「钱来钱往 · 资产不发给云端，这部分没看」"));
    let told = instructions(TODAY, &flow, &[]);
    assert!(told.contains("钱来钱往 · 资产") && !told.contains("钱来钱往 · 收支") && !told.contains("钱来钱往、"), "{told}");
    // an earlier lookup goes by its part; one from before the split needs both
    let q = |m: &str| Query { module: Some(m.into()), label: String::new(), state: "ok".into(), result: String::new(), records: vec![] };
    assert!(flow.may_send(&q(FIN_FLOW)) && !flow.may_send(&q(FIN_ASSETS)) && !flow.may_send(&q("finance")));
    assert!(all().may_send(&q("finance")) && !Access { hidden: vec!["finance".into()], ..all() }.may_send(&q(FIN_FLOW)));
    // the page: 收支 sent, 资产 and the 报表's 资产 tab only where
    let at = |p: &str, filter: Option<&str>| page_query(&c, &flow, TODAY, &PageContext { filter: filter.map(str::to_string), ..page("finance", Some(p), None, &[]) }).unwrap().state;
    assert_eq!((at("收支", None), at("资产", None), at("报表", Some("资产 · CNY")), at("报表", Some("2026 年 10 月 · CNY"))), ("ok".into(), "blocked".into(), "blocked".into(), "ok".into()));
    let assets = Access { cloud: true, cloud_allowed: vec![FIN_ASSETS.into()], ..all() };
    assert_eq!(ask(&c, &assets, "pomelo_finance", json!({ "view": "assets" })).module.as_deref(), Some(FIN_ASSETS));
    assert_eq!(ask(&c, &assets, "pomelo_finance", json!({ "view": "fixed" })).state, "blocked");
}

#[test]
fn tools_follow_hidden_modules_and_cloud_rules() {
    let c = memory_db();
    let names = |a: &Access| tools(a).iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(&all()).len(), 24); // 10 module tools + search + read + 12 writes
    assert!(names(&all()).contains(&super::super::cite::SEARCH.to_string()));
    assert!(!names(&all()).iter().any(|n| n.contains("vault")));
    assert!(names(&Access { hidden: MODULES.iter().map(|m| m.key.to_string()).collect(), ..all() }).is_empty()); // nothing to read: no search either
    let hidden = Access { hidden: vec!["jobs".into()], ..all() };
    assert!(!names(&hidden).contains(&"pomelo_jobs".to_string()));
    let a = ask(&c, &hidden, "pomelo_jobs", json!({ "view": "stats" }));
    assert_eq!((a.state, a.label.as_str()), ("blocked", "投石问路 · 已隐藏，没看"));

    // a cloud model: 钱来钱往 is offered (to say so) but refused, with the sentence to start with
    let cloud = Access { cloud: true, cloud_allowed: MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect(), ..all() };
    assert_eq!(names(&cloud).len(), 24); // refused writes are offered too, to say so
    assert!(cloud.allows("notes") && cloud.allows("youzi") && !cloud.allows("finance") && !hidden.allows("jobs"));
    let a = ask(&c, &cloud, "pomelo_finance", json!({ "view": "assets" }));
    assert_eq!((a.state, a.label.as_str()), ("blocked", "钱来钱往 · 不发给云端，没看"));
    assert!(a.text.contains("请在回答开头写明「钱来钱往不发给云端，这部分没看」"));
    assert!(instructions(TODAY, &cloud, &[]).contains("「钱来钱往不发给云端，这部分没看」"));
    assert!(instructions(TODAY, &cloud, &[]).contains("今天是 2026-10-12（周一）"));
    assert!(!instructions(TODAY, &all(), &[]).contains("云端"));
    assert_eq!(ask(&c, &cloud, "pomelo_jobs", json!({ "view": "stats" })).state, "ok");
    assert_eq!(ask(&c, &Access { cloud: false, ..cloud.clone() }, "pomelo_finance", json!({ "view": "assets" })).state, "ok");

    assert_eq!(ask(&c, &all(), "pomelo_vault", json!({})).state, "failed");
    let bad = run(&c, &all(), "pomelo_finance", "{not json", TODAY, 4000);
    assert_eq!((bad.state, bad.label.as_str()), ("failed", "钱来钱往 · 没查成"));
    assert!(ask(&c, &all(), "pomelo_finance", json!({ "view": "entries", "from": "2026-13" })).text.contains("日期格式不对"));
    assert!(ask(&c, &all(), "pomelo_jobs", json!({ "view": "nope" })).text.contains("view 只能是"));
}

#[test]
fn bookmarks_in_a_tree_found_and_read() {
    let c = memory_db();
    let ids = crate::modules::bookmarks::tests::seed(&c);
    let a = ask(&c, &all(), "pomelo_bookmarks", json!({ "view": "tree" }));
    assert_eq!((a.state, a.label.as_str()), ("ok", "一网打尽 · 全部网址（3 个）"));
    assert!(a.text.contains("- 文件夹「工作」\n  - 文件夹「邮箱」\n    - Gmail：https://mail.google.com"), "{}", a.text);
    let a = ask(&c, &all(), "pomelo_bookmarks", json!({ "view": "search", "keyword": "邮箱 mail" }));
    assert!(a.text.contains("Gmail：https://mail.google.com（在 工作 / 邮箱）") && !a.text.contains("GitHub"), "{}", a.text);
    assert_eq!(a.records.iter().map(|r| r.id).collect::<Vec<_>>(), [ids["Gmail"]]);
    assert!(ask(&c, &all(), "pomelo_bookmarks", json!({ "view": "search" })).text.contains("keyword"));
    let q = page_query(&c, &all(), TODAY, &page("bookmarks", Some("工作"), Some(("bookmark", ids["GitHub"])), &[])).unwrap();
    assert!(q.result.contains("网址：https://github.com/") && q.result.contains("在：工作"), "{}", q.result);
    let hidden = Access { hidden: vec!["bookmarks".into()], ..all() };
    assert_eq!(ask(&c, &hidden, "pomelo_bookmarks", json!({ "view": "tree" })).state, "blocked");
}

#[test]
fn lines_say_their_records_where_a_write_may_follow() {
    let c = memory_db();
    let ids = crate::modules::bookmarks::tests::seed(&c);
    seed_jobs(&c);
    let run = |tool: &str, args: Value, tags: Tags| super::run_as(&c, &all(), tool, &args.to_string(), TODAY, 4000, tags).text;
    let tree = run("pomelo_bookmarks", json!({ "view": "tree" }), Tags::Muse);
    // under its folder still, and the folder says its own
    assert!(tree.contains(&format!("\n    - 〔bookmark {}〕Gmail：", ids["Gmail"])) && tree.contains("〕文件夹「工作」"), "{tree}");
    let jobs = json!({ "view": "list" });
    assert!(run("pomelo_jobs", jobs.clone(), Tags::All).contains("- 〔job "));
    assert!(!run("pomelo_jobs", jobs.clone(), Tags::Muse).contains('〔') && !run("pomelo_jobs", jobs, Tags::None).contains('〔'));
}

#[test]
fn cloud_settings_default_to_finance_assets_local_only() {
    let p = crate::youzi::store::tests::memory_db();
    let made = [Made { key: "list/3".into(), name: "游戏".into(), template: Template::List }, Made { key: "progress/4".into(), name: "日语".into(), template: Template::Progress }];
    let allowed = |p: &Connection| cloud_settings(p, &made).unwrap().into_iter().filter(|s| s.allowed).map(|s| s.module).collect::<Vec<_>>();
    assert_eq!(allowed(&p), ["todo", "books", "films", "games", "drawing", "packing", FIN_FLOW, "jobs", "notes", "articles", "days", "bookmarks", "site", "janitor", "list/3", "progress/4"]);
    // the one 钱来钱往 switch from before goes on as 资产's; it can't be set any more
    pref_set(&p, CLOUD_KEY, &HashMap::from([("finance".to_string(), true)])).unwrap();
    assert!(allowed(&p).contains(&FIN_ASSETS.to_string()));
    assert!(set_cloud(&p, "finance", false, &made).is_err());
    set_cloud(&p, FIN_FLOW, false, &made).unwrap();
    set_cloud(&p, "notes", false, &made).unwrap();
    set_cloud(&p, "list/3", false, &made).unwrap();
    set_cloud(&p, "site", false, &made).unwrap();
    assert_eq!(cloud_allowed(&p, &["list/3".into(), "progress/4".into(), "list/9".into()]), ["todo", "books", "films", "games", "drawing", "packing", FIN_ASSETS, "jobs", "articles", "days", "bookmarks", "janitor", "progress/4", "list/9"]);
    // 呦呦漫游 has a switch but never a tool
    assert!(!tools(&all()).iter().any(|t| t.to_string().contains("site")));
    assert_eq!(cloud_settings(&p, &made).unwrap().last().unwrap().label, "日语");
    assert!(set_cloud(&p, "vault", true, &made).is_err() && set_cloud(&p, "list/9", true, &made).is_err());
}

#[test]
fn follow_ups_now_and_this_week() {
    let c = memory_db();
    let [a, b, ..] = seed_jobs(&c);
    let r = ask(&c, &all(), "pomelo_jobs", json!({ "view": "follow_up" }));
    assert_eq!(r.label, "投石问路 · 该跟进的投递（1 份，本周还有 1 份）");
    assert!(r.text.contains("现在该跟进：\n- 甲公司 · 产品经理：已投递 2026-09-20，等了 22 天"), "{}", r.text);
    assert!(r.text.contains("本周内会到期：\n- 乙公司 · 产品经理：已投递 2026-10-01，等了 11 天，2026-10-15 到期"), "{}", r.text);
    assert!(!r.text.contains("丙公司") && !r.text.contains("丁公司"));
    assert_eq!(r.records.iter().map(|x| x.id).collect::<Vec<_>>(), [a, b]);
    assert_eq!((r.records[0].module.as_str(), r.records[0].kind.as_str()), ("jobs", "job"));
}

#[test]
fn job_stats_are_the_pages_numbers() {
    let c = memory_db();
    seed_jobs(&c);
    let s = jobs::stats(&c, TODAY).unwrap();
    assert_eq!((s.applied, s.this_week, s.ongoing, s.got), (4, 0, 4, 0));
    let funnel: Vec<(String, i64, i64)> = s.funnel.iter().map(|f| (f.name.clone(), f.done, f.have)).collect();
    assert_eq!(funnel[0], ("已投递".into(), 4, 4));
    assert!(funnel.contains(&("面试".into(), 1, 1)));
    assert_eq!(s.weeks.last().unwrap().from, "2026-10-12");
    assert_eq!(s.weeks.iter().map(|b| b.count).sum::<i64>(), 4);
    assert_eq!(s.days.len(), 30);
    let r = ask(&c, &all(), "pomelo_jobs", json!({ "view": "stats" }));
    assert!(r.text.starts_with("今天 2026-10-12。投出 4 份（有投递日期的），本周投了 0 份，进行中 4 份，拿到 0 份。"), "{}", r.text);
    assert!(r.text.contains("- 已投递：4 / 4 份"));
    let list = ask(&c, &all(), "pomelo_jobs", json!({ "view": "list", "status": "面试" }));
    assert_eq!(list.label, "投石问路 · 投递 · 状态含「面试」（1 份）");
    assert!(list.text.contains("丁公司") && list.text.contains("时间线：已投递 2026-09-01 → 面试 2026-09-15"), "{}", list.text);
}

#[test]
fn assets_over_half_a_year() {
    let c = memory_db();
    seed_finance(&c);
    let r = ask(&c, &all(), "pomelo_finance", json!({ "view": "assets" }));
    assert_eq!(r.label, "钱来钱往 · 总资产 2026 年 4 月 13 日 – 10 月 12 日（3 次更新）");
    // the same totals as the page (finance::assets)
    let totals: Vec<i64> = finance::assets(&c).unwrap().totals.iter().filter_map(|t| t.total_cny).collect();
    assert_eq!(totals, [153_000, 253_000, 408_000]);
    assert!(r.text.contains("最早 2026-05-01 ¥1,530，最近 2026-10-01 ¥4,080，变化 +¥2,550（+166.7%）"), "{}", r.text);
    assert!(r.text.contains("- 招行（银行 · 人民币）：2026-05-01 ¥1,000 → 2026-10-01 ¥3,000，变化 +¥2,000（+200.0%）"), "{}", r.text);
    assert!(r.text.contains("- DBS（银行 · 新加坡元）：2026-05-01 S$100 → 2026-10-01 S$200"), "{}", r.text);
    // a shorter range keeps the balance before it as the start
    let r = ask(&c, &all(), "pomelo_finance", json!({ "view": "assets", "from": "2026-07-01" }));
    assert!(r.text.contains("这段时间之前最后一次：2026-05-01 ¥1,530。"), "{}", r.text);
    assert!(r.text.contains("- 招行（银行 · 人民币）：2026-05-01 ¥1,000 → 2026-10-01 ¥3,000"), "{}", r.text);
}

#[test]
fn entries_of_a_month_spread_periods_like_the_reports() {
    let c = memory_db();
    seed_finance(&c);
    assert_eq!(finance::share_between(7000, "2026-09-28", Some("2026-10-04"), "2026-09-01", "2026-09-30"), 3000);
    assert_eq!(finance::spread(7000, "2026-09-28", "2026-10-04")[0].1, 3000);
    assert_eq!(finance::share_between(7000, "2026-09-28", Some("2026-10-04"), "2026-09-01", "2026-12-31"), 7000);
    assert_eq!(finance::share_between(500, "2026-09-02", None, "2026-09-03", "2026-09-30"), 0);
    let r = ask(&c, &all(), "pomelo_finance", json!({ "view": "entries", "from": "2026-09", "to": "2026-09", "flow": "out" }));
    assert_eq!(r.label, "钱来钱往 · 2026 年 9 月支出（3 笔）");
    let month: i64 = finance::totals(&c).unwrap().iter().filter(|t| t.month == "2026-09" && t.flow == Flow::Out).map(|t| t.amount).sum();
    assert_eq!(month, 126_500);
    assert!(r.text.contains("支出（人民币）合计 ¥1,265；按分类：住房 ¥1,200（94.9%）、餐饮 ¥65（5.1%）"), "{}", r.text);
    assert!(r.text.contains("- 2026-09-28 – 2026-10-04（记小额） 支出 餐饮 ¥70，算进这段的 ¥30"), "{}", r.text);
    assert_eq!(r.records.len(), 3);
    assert_eq!(r.records[0].day.as_deref(), Some("2026-09-28"));
    let both = ask(&c, &all(), "pomelo_finance", json!({ "view": "entries", "from": "2026-09-01", "to": "2026-09-30" }));
    assert!(both.text.contains("收入（新加坡元）合计 S$500"), "{}", both.text);
    let months = ask(&c, &all(), "pomelo_finance", json!({ "view": "months", "from": "2026-09", "to": "2026-10" }));
    assert!(months.text.contains("- 2026 年 9 月 人民币：支出 ¥1,265（住房 ¥1,200、餐饮 ¥65），收入 ¥0，结余 -¥1,265"), "{}", months.text);
}

#[test]
fn results_are_cut_to_the_budget() {
    let f = Found::new("x".into(), vec!["头".into()]).rows((0..100).map(|i| Row { text: format!("- 第 {i} 行有一些文字"), rec: Some(rec("notes", "note", i, "t")) }).collect());
    let (text, recs) = f.render(120);
    assert!(text.starts_with("头\n- 第 0 行"));
    let shown = text.lines().filter(|l| l.starts_with("- ")).count();
    assert!(shown > 0 && shown < 100);
    assert_eq!(recs.len(), shown);
    assert!(text.ends_with(&format!("……还有 {} 条没列出（可以缩短时间段或加条件再查）", 100 - shown)));
    let (all, recs) = Found::new("x".into(), vec![]).section("空的", vec![]).render(1000);
    assert_eq!((all.as_str(), recs.len()), ("空的：没有", 0));
}

#[test]
fn wording_helpers() {
    assert_eq!(span("2026-09-01", "2026-09-30"), "2026 年 9 月");
    assert_eq!(span("2026-01-01", "2026-12-31"), "2026 年");
    assert_eq!(span("2026-09-03", "2026-10-12"), "2026 年 9 月 3 日 – 10 月 12 日");
    assert_eq!(span("2025-12-30", "2026-01-02"), "2025 年 12 月 30 日 – 2026 年 1 月 2 日");
    assert_eq!(span("2026-10-12", "2026-10-12"), "2026 年 10 月 12 日");
    assert_eq!(money(123_456, Currency::Cny), "¥1,234.56");
    assert_eq!(money(100_000, Currency::Sgd), "S$1,000");
    assert_eq!(money(-350, Currency::Usd), "-US$3.50");
    assert_eq!(money(1_200_000, Currency::Jpy), "JP¥12,000");
    assert_eq!(money(0, Currency::Hkd), "HK$0");
    assert_eq!(day_of("2026-02", true).unwrap(), "2026-02-28");
    assert_eq!(day_of("2026", false).unwrap(), "2026-01-01");
    assert_eq!(day_of("2026/10/01", false).unwrap(), "2026-10-01");
    assert!(day_of("2026-13", false).is_err() && day_of("昨天", false).is_err() && day_of("2026年1", false).is_err());
    assert_eq!(rule_text("weekly:1,3"), "每周一、三");
    assert_eq!(rule_text("after:2w"), "做完后过 2 周");
    assert_eq!(rule_text("yearly:03-01/2"), "每 2 年的 03-01");
}

/// Every view of every tool answers on an empty database and on seeded data.
#[test]
fn every_view_runs() {
    for seeded in [false, true] {
        let c = memory_db();
        if seeded {
            seed_jobs(&c);
            seed_finance(&c);
            notes::create(&c, from(json!({ "content": "今天读完了 #读书 一本书" }))).unwrap();
        }
        for t in tools(&all()).into_iter().filter(|t| t["function"]["parameters"]["properties"]["view"].is_object()) {
            let name = t["function"]["name"].as_str().unwrap();
            for view in t["function"]["parameters"]["properties"]["view"]["enum"].as_array().unwrap() {
                for kind in if name == MEDIA_TOOL { MEDIA_KINDS } else { &[""] } {
                    let mut args = json!({ "view": view, "keyword": "读" });
                    if name == MEDIA_TOOL { args["kind"] = json!(kind); }
                    let a = ask(&c, &all(), name, args);
                    assert!(a.state == "ok" || (a.state == "failed" && a.text.starts_with("没查成：")), "{name} {view}: {a:?}");
                    assert!(!a.label.is_empty() && !a.text.is_empty());
                }
            }
        }
    }
}

/// Every view over the real import files (local only, gitignored): labels and sizes only.
/// Run: cargo test real_views -- --ignored --nocapture
#[test]
#[ignore]
fn real_views() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../prototype");
    let mut c = memory_db();
    let scratch = crate::db::tests::temp_dir("real-views");
    for f in ["pomelo-import.json", "todo-import.json", "jobs-import.json", "notes-import.json"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(f)) {
            crate::transfer::apply(&mut c, &text, true, &scratch).unwrap();
        }
    }
    let today = crate::modules::todo::today(&c).unwrap();
    for t in tools(&all()).into_iter().filter(|t| t["function"]["parameters"]["properties"]["view"].is_object()) {
        let name = t["function"]["name"].as_str().unwrap();
        for view in t["function"]["parameters"]["properties"]["view"]["enum"].as_array().unwrap() {
            for kind in if name == MEDIA_TOOL { MEDIA_KINDS } else { &[""] } {
                let mut args = json!({ "view": view, "keyword": "的" });
                if name == MEDIA_TOOL { args["kind"] = json!(kind); }
                let a = run(&c, &all(), name, &args.to_string(), &today, MAX_RESULT);
                assert!(a.state == "ok" || a.text.starts_with("没查成："), "{name} {view}: {a:?}");
                println!("{name} {view}: {} · {} lines · ~{} tokens · {} records", a.label, a.text.lines().count(), super::super::context::estimate(&a.text), a.records.len());
                assert!(super::super::context::estimate(&a.text) <= MAX_RESULT + 200);
            }
        }
    }
}

#[test]
fn stuck_tasks_and_idle_goals() {
    let c = memory_db();
    let g = todo::create_group(&c, "学习").unwrap().id;
    let goal = todo::create_goal(&c, from(json!({ "groupId": g, "name": "论文" }))).unwrap().id;
    let busy = todo::create_goal(&c, from(json!({ "groupId": g, "name": "健身" }))).unwrap().id;
    todo::create_task_on(&c, from(json!({ "groupId": g, "goalId": goal, "title": "交开题报告", "dueDate": "2026-10-01" })), TODAY).unwrap();
    let old = todo::create_task_on(&c, from(json!({ "groupId": g, "title": "整理书架" })), TODAY).unwrap().id;
    c.execute("UPDATE todo_tasks SET created_at = '2026-09-01T04:00:00Z' WHERE id = ?1", [old]).unwrap();
    todo::create_task_on(&c, from(json!({ "groupId": g, "title": "新加的" })), TODAY).unwrap();
    let ran = todo::create_task_on(&c, from(json!({ "groupId": g, "goalId": busy, "title": "跑步" })), TODAY).unwrap().id;
    todo::set_done_on(&c, ran, true, TODAY).unwrap();
    let r = ask(&c, &all(), "pomelo_todo", json!({ "view": "stuck" }));
    assert_eq!(r.label, "一步一步 · 拖着的任务和没动的目标（过期 1 件，久没动 1 件，目标 1 个）");
    assert!(r.text.contains("过期的（过期久的在前）：\n- 交开题报告（截止 2026-10-01 · 过期 11 天 · 学习 / 论文）"), "{}", r.text);
    assert!(r.text.contains("- 整理书架（学习） · 加入于 2026-09-01，41 天了"), "{}", r.text);
    assert!(r.text.contains("没动的目标：\n- 论文（进度 0 / 1 · 还没有完成过 · 学习）"), "{}", r.text);
    assert!(!r.text.contains("新加的") && !r.text.contains("健身"));
}

#[test]
fn job_moves_in_a_fortnight() {
    let c = memory_db();
    seed_jobs(&c);
    let r = ask(&c, &all(), "pomelo_jobs", json!({ "view": "moves" }));
    assert_eq!(r.label, "投石问路 · 2026 年 9 月 29 日 – 10 月 12 日的进展（2 步）");
    assert!(r.text.contains("勾了 2 步，涉及 2 份投递；其中新投出 2 份"), "{}", r.text);
    assert!(r.text.contains("- 2026-10-10 丙公司 · 产品经理：已投递（现在：已投递）\n- 2026-10-01 乙公司"), "{}", r.text);
}

#[test]
fn taste_for_recommendations() {
    let c = memory_db();
    for (t, by, country, rating, status) in [("沙丘", "赫伯特", "美国", Some(5), "done"), ("三体", "刘慈欣", "中国", Some(4), "done"), ("平庸之作", "某人", "美国", Some(2), "done"), ("想读的", "某人", "日本", None, "todo")] {
        books::create(&c, from(json!({ "title": t, "author": by, "country": country, "rating": rating, "status": status, "finishedYear": if status == "done" { Some("2025") } else { None } }))).unwrap();
    }
    let r = ask(&c, &all(), MEDIA_TOOL, json!({ "kind": "books", "view": "taste" }));
    assert_eq!(r.label, "摸鱼读读 · 口味（4 星以上 2 本）");
    assert!(r.text.contains("读完的 3 本里，打了 4 星以上的 2 本（含重读的星级）"), "{}", r.text);
    assert!(r.text.contains("国家：中国 1、美国 1"), "{}", r.text);
    assert!(r.text.contains("4 星以上的（星级高的在前）：\n- 《沙丘》（作者 赫伯特 · 美国 · 未分类 · 已读 · 2025 读完 · ★5）\n- 《三体》"), "{}", r.text);
    assert!(r.text.contains("已经在单子里的（全部 4 本）：\n- 《沙丘》、《三体》、《平庸之作》、《想读的》"), "{}", r.text);
    assert_eq!(r.records.len(), 2);
}

#[test]
fn notes_by_any_word_and_recent_topics() {
    let c = memory_db();
    for (text, at) in [("晨跑五公里 #运动", "2026-10-10T01:00:00Z"), ("读书时想到跑步的节奏 #读书", "2026-10-09T01:00:00Z"), ("读完一本书 #读书", "2026-10-08T01:00:00Z"), ("很久以前 #读书", "2026-01-01T01:00:00Z")] {
        let id = notes::create(&c, from(json!({ "content": text }))).unwrap().id;
        c.execute("UPDATE notes SET created_at = ?1 WHERE id = ?2", (at, id)).unwrap();
    }
    let r = ask(&c, &all(), "pomelo_notes", json!({ "view": "search", "keyword": "跑步 读书" }));
    assert_eq!(r.label, "念念不忘 · 「跑步 读书」相关的笔记（3 条）");
    let order: Vec<&str> = r.text.lines().filter(|l| l.starts_with("- ")).map(|l| l.split('：').nth(1).unwrap_or("")).collect();
    assert!(order[0].starts_with("读书时想到跑步"), "{order:?}"); // both words first
    let r = ask(&c, &all(), "pomelo_notes", json!({ "view": "recent" }));
    assert!(r.label.ends_with("的笔记（3 条）"), "{}", r.label);
    assert!(r.text.contains("这段时间用得最多的标签：#读书 2、#运动 1。"), "{}", r.text);
}

#[test]
fn days_soon_list_brief_and_documents_without_notes() {
    let c = memory_db();
    let add = |v: Value| days::create(&c, from(v), TODAY).unwrap().id;
    let mom = add(json!({ "kind": "birthday", "name": "妈妈", "date": "1965-10-19", "remind": [7], "ideas": "围巾", "gifts": [{ "year": "2025", "gift": "保温杯" }] }));
    let passport = add(json!({ "kind": "document", "name": "护照", "date": "2026-11-11", "remind": [30, 7], "note": "号码 E123" }));
    add(json!({ "kind": "day", "name": "在一起", "date": "2020-12-01", "repeat": "year" }));
    add(json!({ "kind": "day", "name": "搬家", "date": "2026-03-01" }));
    let r = ask(&c, &all(), "pomelo_days", json!({ "view": "soon" }));
    assert_eq!(r.label, "来日方长 · 快到的日子（2 个）");
    assert!(r.text.contains("- 妈妈：生日 · 1965-10-19 出生 · 下一次 2026-10-19 · 还有 7 天 · 满 61 岁 · 提前 7 天提醒 · 礼物点子：围巾 · 送过：2025 保温杯"), "{}", r.text);
    assert!(r.text.contains("- 护照：证件 · 2026-11-11 到期 · 还有 30 天 · 提前 30 天、提前 7 天提醒\n"), "{}", r.text);
    assert!(r.text.contains("其他日子：\n- 在一起：纪念日 · 2020-12-01 · 每年 · 下一次 2026-12-01 · 还有 50 天 · 第 6 周年"), "{}", r.text);
    assert!(!r.text.contains("E123") && !r.text.contains("搬家"));
    assert_eq!(r.records.iter().map(|x| x.id).collect::<Vec<_>>()[..2], [mom, passport]);
    let r = ask(&c, &all(), "pomelo_days", json!({ "view": "list" }));
    assert!(r.text.contains("- 搬家：纪念日 · 2026-03-01 · 已经 225 天"), "{}", r.text);
    assert_eq!(ask(&c, &all(), "pomelo_days", json!({ "view": "list", "kind": "birthday" })).records.len(), 1);
    assert_eq!(ask(&c, &all(), "pomelo_days", json!({ "view": "list", "keyword": "保温杯" })).records[0].id, mom);
    assert!(ask(&c, &all(), "pomelo_days", json!({ "view": "list", "keyword": "E123" })).records.is_empty());
    let (_, text, _) = record_text(&c, TODAY, &PageRef { kind: "day".into(), id: passport }).unwrap();
    assert!(!text.contains("E123"), "{text}");
    // 今日简报: a lead day or the day itself
    let (parts, _) = brief_parts(&c, &all(), TODAY, 1200).unwrap();
    let p = parts.iter().find(|p| p.title == "来日方长").unwrap();
    assert!(p.text.contains("妈妈") && p.text.contains("护照") && !p.text.contains("在一起"), "{}", p.text);
    let (parts, _) = brief_parts(&c, &all(), "2026-10-13", 1200).unwrap();
    assert!(parts.iter().all(|p| p.title != "来日方长"));
}

#[test]
fn made_lists_and_progress() {
    let c = memory_db();
    let (games, [plat, _, rate, _, _]) = lists::tests::seed(&c);
    let zelda = lists::create_item(&c, games, from(json!({ "name": "塞尔达", "values": { plat.to_string(): "Switch", rate.to_string(): 5 } }))).unwrap().id;
    lists::create_item(&c, games, from(json!({ "name": "星露谷" }))).unwrap();
    progress::tests::seed(&c);
    let access = Access { made: made(&c), ..all() };
    let names: Vec<String> = tools(&access).iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect();
    assert!(names.contains(&LISTS_TOOL.to_string()) && names.contains(&PROGRESS_TOOL.to_string()));
    let hidden = Access { hidden: vec!["list/1".into()], ..access.clone() };
    assert!(!tools(&hidden).iter().any(|t| t["function"]["name"] == LISTS_TOOL));

    let r = ask(&c, &access, LISTS_TOOL, json!({ "view": "lists" }));
    assert!(r.text.contains("- 游戏（2 条）：字段 名称、平台（单选：Switch、PC）、标签（多选：解谜、冒险、独立）、评分（评分）"), "{}", r.text);
    let r = ask(&c, &access, LISTS_TOOL, json!({ "view": "items", "keyword": "switch" }));
    assert_eq!((r.label.as_str(), r.module.as_deref()), ("五花八门 · 游戏（1 条）", Some("list/1")));
    assert!(r.text.contains("- 塞尔达：平台 Switch · 评分 ★★★★★"), "{}", r.text);
    assert_eq!((r.records[0].module.as_str(), r.records[0].kind.as_str(), r.records[0].id), ("list/1", "list_item", zelda));

    let r = ask(&c, &access, PROGRESS_TOOL, json!({ "view": "overview" }));
    assert!(r.text.contains("动画（季 → 集）：\n- 第一季：完成 1 / 3 集，进行中 1；下一集 2 相遇；还剩 2 集，最近 6 个月完成 1 集（每月约 0.2 集），照这个速度还要约 12 个月，2027 年 10 月前后完成"), "{}", r.text);
    let r = ask(&c, &access, PROGRESS_TOOL, json!({ "view": "lessons", "name": "动画 第一季", "status": "done" }));
    assert!(r.text.contains("- 1 出发（正篇）：已完成（2026-09）") && !r.text.contains("相遇"), "{}", r.text);
    assert!(ask(&c, &access, PROGRESS_TOOL, json!({ "view": "lessons", "name": "第二季" })).text.contains("有：动画 · 第一季"));

    // a cloud model without 游戏: named, 动画 still read
    let cloud = Access { cloud: true, cloud_allowed: vec!["progress/2".into()], ..access.clone() };
    let r = ask(&c, &cloud, LISTS_TOOL, json!({ "view": "lists" }));
    assert_eq!(r.state, "blocked");
    assert!(r.text.contains("「游戏不发给云端，这部分没看」"));
    assert_eq!(ask(&c, &cloud, PROGRESS_TOOL, json!({ "view": "overview" })).state, "ok");
    assert!(instructions(TODAY, &cloud, &[]).contains("游戏"));
    assert!(!cloud.allows("list/1") && cloud.allows("progress/2") && !cloud.allows("list"));

    // the page and a record in full
    let ctx = PageContext { module: "list/1".into(), record: Some(PageRef { kind: "list_item".into(), id: zelda }), ..Default::default() };
    let q = page_query(&c, &access, TODAY, &ctx).unwrap();
    assert_eq!(q.label, "游戏：塞尔达");
    assert!(q.result.contains("平台：Switch") && q.result.contains("评分：★★★★★"), "{}", q.result);
    assert_eq!(page_query(&c, &cloud, TODAY, &ctx).unwrap().state, "blocked");
    let (_, text, rc) = record_text(&c, TODAY, &PageRef { kind: "progress_lesson".into(), id: 1 }).unwrap();
    assert!(text.contains("动画 · 第一季：1 出发") && rc.parent.is_some(), "{text}");
}

/// An article with its created / last changed stamps.
fn article_at(c: &Connection, content: &str, made: &str, changed: &str) -> i64 {
    let id = articles::create(c, from(json!({ "content": content }))).unwrap().id;
    c.execute("UPDATE articles SET created_at = ?1, updated_at = ?2 WHERE id = ?3", rusqlite::params![made, changed, id]).unwrap();
    id
}

#[test]
fn articles_are_listed_searched_and_read_but_never_locked_or_trashed() {
    let c = memory_db();
    let at = |content: &str, stamp: &str| article_at(&c, content, stamp, stamp);
    let tokyo = at("# 东京的第三天\n#旅行/日本 早上被香味叫醒。\n\n去了筑地市场。", "2026-10-10T04:00:00.000Z");
    let plan = at("# 搬家计划\n#生活 下个月搬家，先找房子。", "2026-10-11T04:00:00.000Z");
    let secret = at("# 给小林的信\n#私人 搬家的事先别说。", "2026-10-11T05:00:00.000Z");
    let gone = at("# 扔掉的草稿\n#生活 搬家清单", "2026-10-11T06:00:00.000Z");
    articles::set_locked(&c, secret, true, &crate::modules::vault::test_key()).unwrap();
    articles::trash(&c, gone).unwrap();
    let ids = |r: &Answer| r.records.iter().map(|x| x.id).collect::<Vec<_>>();
    // search: any word; the line it is in shows; locked and trashed never
    let r = ask(&c, &all(), "pomelo_articles", json!({ "view": "search", "keyword": "搬家 房子" }));
    assert_eq!((r.state, ids(&r)), ("ok", vec![plan]));
    assert!(r.text.contains(&format!("- 编号 {plan}《搬家计划》 #生活 · 改于 2026-10-11（昨天）：下个月搬家，先找房子。")) && !r.text.contains("小林") && !r.text.contains("草稿"), "{}", r.text);
    let r = ask(&c, &all(), "pomelo_articles", json!({ "view": "recent" }));
    assert_eq!(ids(&r), [plan, tokyo]);
    assert_eq!(ask(&c, &all(), "pomelo_articles", json!({ "view": "list", "tag": "旅行" })).records.len(), 1);
    assert!(ask(&c, &all(), "pomelo_articles", json!({ "view": "list", "list": "trash" })).text.contains("list 只能是"));
    let r = ask(&c, &all(), "pomelo_articles", json!({ "view": "tags" }));
    assert!(r.text.contains("- #旅行：1 篇") && r.text.contains("- #旅行/日本：1 篇") && r.text.contains("- #生活：1 篇") && !r.text.contains("私人"), "{}", r.text);
    // read: the whole Markdown; never a locked one or the trash
    let r = ask(&c, &all(), "pomelo_articles", json!({ "view": "read", "id": tokyo }));
    assert!(r.text.contains("#旅行/日本 早上被香味叫醒。\n\n去了筑地市场。") && r.text.contains("（全文到这里）") && ids(&r) == [tokyo], "{}", r.text);
    for id in [secret, gone] {
        let r = ask(&c, &all(), "pomelo_articles", json!({ "view": "read", "id": id }));
        assert!(r.state == "failed" && !r.text.contains("别说") && !r.text.contains("清单"), "{}", r.text);
        assert!(record_text(&c, TODAY, &PageRef { kind: "article".into(), id }).is_err());
    }
    // a long one in parts
    let long = at(&format!("# 长文\n{}", (1..=400).map(|i| format!("第 {i} 段，写了一些字。")).collect::<Vec<_>>().join("\n")), "2026-10-09T04:00:00.000Z");
    let r = run(&c, &all(), "pomelo_articles", &json!({ "view": "read", "id": long }).to_string(), TODAY, 800);
    assert!(r.text.contains("第 1 段，") && !r.text.contains("第 400 段") && r.text.contains("接着读用 view read"), "{}", r.text);
    let next: i64 = r.text.split("start ").nth(1).unwrap().chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap();
    let r = run(&c, &all(), "pomelo_articles", &json!({ "view": "read", "id": long, "start": next }).to_string(), TODAY, 800);
    assert!(!r.text.contains("第 1 段，") && r.text.contains(&format!("第 {} 段，", next - 1)), "{}", r.text);
    // the page: a locked / trashed one only by its title
    let q = page_query(&c, &all(), TODAY, &page("articles", None, Some(("article", secret)), &[])).unwrap();
    assert!(q.result.contains("《给小林的信》（加密了") && !q.result.contains("别说") && q.records.is_empty(), "{}", q.result);
    let q = page_query(&c, &all(), TODAY, &page("articles", Some("废纸篓"), Some(("article", gone)), &[])).unwrap();
    assert!(q.result.contains("《扔掉的草稿》（在废纸篓里") && !q.result.contains("清单"), "{}", q.result);
    let q = page_query(&c, &all(), TODAY, &page("articles", None, Some(("article", tokyo)), &[("article", plan), ("article", secret)])).unwrap();
    assert!(q.result.contains("去了筑地市场。") && q.result.contains("先找房子") && q.result.contains("- 《给小林的信》（加密了") && !q.result.contains("别说"), "{}", q.result);
    assert_eq!((q.records.len(), q.label.as_str()), (2, "文章：东京的第三天"));
    // hidden, or not for this cloud model
    assert_eq!(ask(&c, &Access { hidden: vec!["articles".into()], ..all() }, "pomelo_articles", json!({ "view": "recent" })).state, "blocked");
    let cloud = Access { cloud: true, cloud_allowed: vec!["notes".into()], ..all() };
    assert_eq!(ask(&c, &cloud, "pomelo_articles", json!({ "view": "recent" })).state, "blocked");
    assert_eq!(page_query(&c, &cloud, TODAY, &page("articles", None, Some(("article", tokyo)), &[])).unwrap().state, "blocked");
}

#[test]
fn the_years_articles_are_read_by_month_and_counted() {
    let c = memory_db();
    article_at(&c, "# 春天\n#散步 沿着河边走了一圈。", "2026-03-02T04:00:00.000Z", "2026-03-02T04:00:00.000Z");
    article_at(&c, "# 旧文\n去年写的，今年三月又改了。", "2025-06-01T04:00:00.000Z", "2026-03-20T04:00:00.000Z");
    let secret = article_at(&c, "# 秘密\n不给看。", "2026-03-05T04:00:00.000Z", "2026-03-05T04:00:00.000Z");
    articles::set_locked(&c, secret, true, &crate::modules::vault::test_key()).unwrap();
    let march = month_part(&c, &all(), "2026-03").unwrap();
    assert!(march.contains("【见字如面的文章 2 篇】") && march.contains("- 03-02 新写《春天》 #散步：沿着河边走了一圈。\n- 03-20 改了（写于 2025-06-01）《旧文》：去年写的，今年三月又改了。") && !march.contains("秘密"), "{march}");
    let n = year_counts(&c, &all(), "2026-01-01", "2026-12-31").unwrap();
    let get = |l: &str| n.iter().find(|x| x.label == l).unwrap().n;
    assert_eq!((get("新写的文章"), get("新写的文章的字数")), (1, 11));
    let cloud = Access { cloud: true, cloud_allowed: vec!["notes".into()], ..all() };
    assert!(!month_part(&c, &cloud, "2026-03").unwrap().contains("春天") && year_left_out(&cloud).contains(&"见字如面"));
}

#[test]
fn recent_notes_fall_back_to_the_latest_month_with_notes() {
    let c = memory_db();
    let id = notes::create(&c, from(json!({ "content": "旧想法 #读书" }))).unwrap().id;
    c.execute("UPDATE notes SET created_at = ?1 WHERE id = ?2", ("2026-02-20T04:00:00Z", id)).unwrap();
    let r = ask(&c, &all(), "pomelo_notes", json!({ "view": "recent" }));
    assert!(r.text.starts_with("最近 30 天（2026-09-13 至 2026-10-12）没有笔记，下面是最近有笔记的 30 天。"), "{}", r.text);
    assert!(r.label.ends_with("的笔记（1 条）") && r.text.contains("旧想法"), "{}", r.text);
    // a range the model chose stays as asked
    let r = ask(&c, &all(), "pomelo_notes", json!({ "view": "recent", "from": "2026-09-01" }));
    assert!(r.text.contains("记了 0 条") && r.text.contains("最近一条记于 2026-02-20"), "{}", r.text);
}

#[test]
fn drawing_pace_and_finish() {
    let lesson = |status: Mark, month: Option<&str>| drawing::Lesson { id: 0, course_id: 1, code: None, kind_id: None, title: "x".into(), status, finished_month: month.map(String::from), note: None, sort_order: 0, created_at: String::new(), updated_at: String::new() };
    let mut ls: Vec<drawing::Lesson> = ["2026-05", "2026-06", "2026-08", "2026-09", "2026-10", "2026-10"].iter().map(|m| lesson(Mark::Done, Some(m))).collect();
    ls.push(lesson(Mark::Done, Some("2026-04"))); // before the six months
    ls.extend((0..4).map(|_| lesson(Mark::Todo, None)));
    let p = drawing::pace(&ls, TODAY);
    assert_eq!((p.recent, p.remaining, p.months_left, p.finish.as_deref()), (6, 4, Some(4), Some("2027-02")));
    assert_eq!(pace_text(&p), "还剩 4 节，最近 6 个月画完 6 节（每月约 1.0 节），照这个速度还要约 4 个月，2027 年 2 月前后画完");
    assert_eq!(drawing::pace(&ls[..7], TODAY).months_left, Some(0));
    assert_eq!(pace_text(&drawing::pace(&ls[6..], TODAY)), "还剩 4 节，最近 6 个月没有画完的，没法估计什么时候画完");
}

#[test]
fn what_a_trip_may_have_forgotten() {
    let c = memory_db();
    let tp = packing::create_template(&c, from(json!({ "name": "出国" }))).unwrap().id;
    for n in ["护照", "充电器"] {
        packing::create_item(&c, packing::List::Template, tp, from(json!({ "name": n }))).unwrap();
    }
    let older = packing::create_trip(&c, from(json!({ "name": "去年大阪", "departOn": "2025-12-01" })), None).unwrap().id;
    packing::create_item(&c, packing::List::Trip, older, from(json!({ "name": "雨伞" }))).unwrap();
    let trip = packing::create_trip(&c, from(json!({ "name": "东京五天", "departOn": "2026-11-01" })), Some(tp)).unwrap().id;
    let passport = packing::items(&c, packing::List::Trip, trip).unwrap().into_iter().find(|i| i.name == "护照").unwrap().id;
    packing::delete_item(&c, packing::List::Trip, passport).unwrap();
    let missing = packing::maybe_missing(&c, trip).unwrap();
    assert_eq!(missing.iter().map(|m| (m.0.as_str(), m.2, m.3)).collect::<Vec<_>>(), [("护照", 1, true), ("雨伞", 1, false)]);
    let r = ask(&c, &all(), "pomelo_packing", json!({ "view": "trip" }));
    assert!(r.text.starts_with("东京五天：出发 2026-11-01（还有 20 天），1 件，已装好 0 件（✓ 是装好的）；用的模板：出国。"), "{}", r.text);
    assert!(r.text.contains("- 护照（其他，1 个清单里有，这次用的模板里有）\n- 雨伞（其他，1 个清单里有）"), "{}", r.text);
}

#[test]
fn biggest_changes_first_in_cny() {
    let c = memory_db();
    seed_finance(&c);
    let r = ask(&c, &all(), "pomelo_finance", json!({ "view": "assets" }));
    assert!(r.text.contains("按人民币折算（期末汇率）变化最大的账户：招行 +¥2,000、DBS +S$100（约 +¥540）。"), "{}", r.text);
    assert!(r.text.contains("- 2026-08-01 ¥2,530（比上次 +¥1,000）\n- 2026-10-01 ¥4,080（比上次 +¥1,550）"), "{}", r.text);
    assert!(r.text.contains("变化 +S$100（+100.0%，约 +¥540）"), "{}", r.text);
}

#[test]
fn earlier_lookups_go_only_where_allowed() {
    let q = |module: &str, state: &str| Past { round: 1, call: ToolCall { id: "c".into(), name: format!("pomelo_{module}"), arguments: "{}".into() }, q: Query { module: Some(module.into()), label: format!("{module} 标签"), state: state.into(), result: format!("{module} 的数据"), records: vec![] }, later: vec![] };
    let mut r = crate::youzi::context::Request {
        history: vec![Msg::new("user", "问"), Msg::new("assistant", "答")],
        looked: vec![(0, vec![q("finance", "ok"), q("jobs", "ok"), q("notes", "blocked")])],
        ..Default::default()
    };
    let cloud = Access { cloud: true, cloud_allowed: vec!["jobs".into(), "notes".into()], ..all() };
    r.with_lookups(|x| cloud.may_send(x));
    let sent = r.messages_with(0, "再问");
    let tools: Vec<(&str, &str)> = sent.iter().flat_map(|m| &m.tool_calls).zip(sent.iter().filter(|m| m.role == "tool")).map(|(c, m)| (c.name.as_str(), m.content.as_str())).collect();
    assert_eq!(tools, [("pomelo_jobs", "jobs 的数据\n（当时查到的，之后可能有变化）"), ("pomelo_notes", "notes 的数据")]);
    assert_eq!(sent.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(), ["user", "assistant", "tool", "tool", "assistant", "user"]);
    assert_eq!((r.history[0].content.as_str(), r.history[1].content.as_str()), ("问", "答"));
    // hidden now: not sent either
    let mut r2 = crate::youzi::context::Request { history: vec![Msg::new("user", "问")], looked: vec![(0, vec![q("jobs", "ok")])], ..Default::default() };
    let hidden = Access { hidden: vec!["jobs".into()], ..all() };
    r2.with_lookups(|x| hidden.may_send(x));
    assert_eq!(r2.messages_with(0, "再问").iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["问", "再问"]);
}

/// An engine tool's file of the 知识库: which sources it was of goes with the call, to be asked about again.
#[test]
fn an_engine_call_says_whose_file_it_read() {
    let kb = [("工作/合同/收购.pdf", 3), ("读书/笔记.md", 8), ("读书/别的.md", 8)];
    let from = |args: Value| from_files(&args.to_string(), kb.into_iter());
    assert_eq!((from(json!({ "file": "工作/合同/收购.pdf" })), from(json!({ "file": "收购.pdf" })), from(json!({ "files": ["笔记.md", { "file": "收购" }] }))), ("kb:3".into(), "kb:3".into(), "kb:3,8".into()));
    assert_eq!(from(json!({ "file": "附件.pdf", "pages": [1] })), FILES);
    let q = |module: Option<&str>| Query { module: module.map(String::from), label: "PDF · 收购.pdf".into(), state: "ok".into(), result: "押金".into(), records: vec![] };
    assert_eq!((kb_sources(&q(Some("kb:3,8"))), kb_sources(&q(Some("files"))), kb_sources(&q(None))), (Some(vec![3, 8]), None, None));
    let sent = |module: Option<&str>, open: bool| {
        let past = Past { round: 1, call: ToolCall { id: "c".into(), name: "pdf_read".into(), arguments: r#"{"file":"收购.pdf"}"#.into() }, q: q(module), later: vec![] };
        let mut r = crate::youzi::context::Request { history: vec![Msg::new("user", "问")], looked: vec![(0, vec![past])], ..Default::default() };
        r.with_lookups(|x| kb_sources(x).map_or_else(|| all().may_send(x), |_| open));
        r.messages_with(0, "再问").len() > 2
    };
    // closed since, or saved before it was known whose (2.2.4): neither its name nor what it said
    assert_eq!([sent(Some("kb:3"), true), sent(Some("kb:3"), false), sent(Some("files"), false), sent(None, true)], [true, false, true, false]);
}

#[test]
fn follow_ups_and_exports_carry_lookups() {
    let p = crate::youzi::store::tests::memory_db();
    let b = crate::youzi::chat::begin_run(&p, None, "这周该跟进哪些投递", "local:x", "X").unwrap();
    let c = memory_db();
    seed_jobs(&c);
    let call = ToolCall { id: "c1".into(), name: "pomelo_jobs".into(), arguments: r#"{"view":"follow_up"}"#.into() };
    save_query(&p, b.run_id, 0, 1, &call, &Query::of(&ask(&c, &all(), &call.name, json!({ "view": "follow_up" })))).unwrap();
    crate::youzi::chat::finish(&p, b.run_id, b.reply_id, &crate::youzi::chat::Outcome { content: "跟进甲公司。".into(), state: "completed", ..Default::default() }).unwrap();
    let mut next = crate::youzi::chat::begin_run(&p, Some(b.session_id), "甲公司是哪天投的", "local:x", "X").unwrap().request;
    assert_eq!(next.looked.len(), 1);
    next.with_lookups(|x| all().may_send(x));
    let sent = next.messages_with(0, "q");
    let at = sent.iter().position(|m| m.role == "tool").unwrap();
    assert_eq!((sent[at - 2].content.as_str(), sent[at - 1].tool_calls[0].arguments.as_str(), sent[at + 1].content.as_str()), ("这周该跟进哪些投递", r#"{"view":"follow_up"}"#, "跟进甲公司。"));
    assert!(sent[at].content.contains("甲公司 · 产品经理：已投递 2026-09-20"), "{}", sent[at].content);
    let md = crate::youzi::export::markdown(&p, b.session_id).unwrap();
    assert!(md.contains("查了：投石问路 · 该跟进的投递（1 份，本周还有 1 份）\n\n<details>\n<summary>查到的内容</summary>"), "{md}");
    assert!(md.contains("```text\n今天 2026-10-12。"), "{md}");
}

fn page(module: &str, page: Option<&str>, record: Option<(&str, i64)>, selected: &[(&str, i64)]) -> PageContext {
    PageContext {
        module: module.into(),
        page: page.map(String::from),
        filter: None,
        record: record.map(|(kind, id)| PageRef { kind: kind.into(), id }),
        selected: selected.iter().map(|(kind, id)| PageRef { kind: (*kind).into(), id: *id }).collect(),
    }
}

#[test]
fn the_page_a_question_is_asked_on() {
    let c = memory_db();
    let [a, ..] = seed_jobs(&c);
    seed_finance(&c);
    let q = page_query(&c, &all(), TODAY, &page("jobs", Some("投递"), Some(("job", a)), &[])).unwrap();
    assert_eq!((q.label.as_str(), q.state.as_str()), ("投递：甲公司 · 产品经理", "ok"));
    assert!(q.result.starts_with("页面：投石问路 · 投递\n打开的投递：\n投递：甲公司 · 产品经理\n"), "{}", q.result);
    assert!(q.result.contains("跟进：等了 22 天，该跟进了（满 14 天）") && q.result.contains("时间线：已投递 2026-09-20"), "{}", q.result);
    assert_eq!(q.records.iter().map(|r| r.id).collect::<Vec<_>>(), [a]);
    // a record from another module is ignored; filters show in the label
    let mut ctx = page("jobs", Some("投递"), Some(("entry", 1)), &[]);
    ctx.filter = Some("状态：面试".into());
    assert_eq!(page_query(&c, &all(), TODAY, &ctx).unwrap().label, "投石问路 · 投递 · 状态：面试");
    // 多选
    let ids: Vec<i64> = finance::entries_between(&c, "2026-09-01", "2026-09-30").unwrap().iter().map(|e| e.id).take(2).collect();
    let picked: Vec<(&str, i64)> = ids.iter().map(|id| ("entry", *id)).collect();
    let q = page_query(&c, &all(), TODAY, &page("finance", Some("收支"), None, &picked)).unwrap();
    assert_eq!(q.label, "钱来钱往 · 选中的 2 条");
    assert!(q.result.contains("选中的 2 条收支：\n- "), "{}", q.result);
    // a cloud model that may not get 钱来钱往: only where; hidden: the same
    let cloud = Access { cloud: true, cloud_allowed: vec!["jobs".into()], ..all() };
    let q = page_query(&c, &cloud, TODAY, &page("finance", Some("收支"), None, &picked)).unwrap();
    assert_eq!((q.state.as_str(), q.result.as_str(), q.records.len()), ("blocked", "页面：钱来钱往 · 收支", 0));
    assert_eq!(q.label, "钱来钱往 · 收支（不发给云端，只带了在哪一页）");
    let hidden = Access { hidden: vec!["jobs".into()], ..all() };
    assert_eq!(page_query(&c, &hidden, TODAY, &page("jobs", None, Some(("job", a)), &[])).unwrap().result, "页面：投石问路");
    // 芝麻开门 and 柚子: nothing; 首页: where
    assert!(page_query(&c, &all(), TODAY, &page("vault", None, Some(("job", a)), &[])).is_none());
    assert!(page_query(&c, &all(), TODAY, &page("youzi", None, None, &[])).is_none());
    assert_eq!(page_query(&c, &all(), TODAY, &page("home", None, None, &[])).unwrap().result, "页面：首页");
    // every kind a page may send reads
    let b = books::create(&c, from(json!({ "title": "沙丘", "note": "很长的备注" }))).unwrap().id;
    let n = notes::create(&c, from(json!({ "content": "一条 #想法" }))).unwrap().id;
    let g = todo::create_group(&c, "学习").unwrap().id;
    let t = todo::create_task_on(&c, from(json!({ "groupId": g, "title": "写论文", "note": "第一章" })), TODAY).unwrap().id;
    for (module, kind, id) in [("books", "book", b), ("notes", "note", n), ("todo", "task", t), ("todo", "group", g)] {
        let q = page_query(&c, &all(), TODAY, &page(module, None, Some((kind, id)), &[])).unwrap();
        assert_eq!(q.records.len(), 1, "{kind}: {}", q.result);
    }
}

#[test]
fn a_question_keeps_its_page_and_the_model_gets_what_it_may() {
    let p = crate::youzi::store::tests::memory_db();
    let c = memory_db();
    let [a, ..] = seed_jobs(&c);
    let q = page_query(&c, &all(), TODAY, &page("jobs", Some("投递"), Some(("job", a)), &[])).unwrap();
    let extras = crate::youzi::chat::Extras { page: Some((q.clone(), "{}".into())), ..Default::default() };
    let s = crate::youzi::library::create(&p, "x", "", None).unwrap();
    let b = crate::youzi::chat::begin_run_in(&p, s, &["这条投递该怎么跟进".to_string()], "local:x", "X", &extras).unwrap();
    let mut r = b.request.clone();
    r.with_page(|_| true);
    assert!(r.prompt.starts_with("这条投递该怎么跟进\n\n【我正在看的页面】\n页面：投石问路 · 投递\n打开的投递："), "{}", r.prompt);
    let mut only = b.request.clone();
    only.with_page(|_| false);
    assert_eq!(only.prompt, "这条投递该怎么跟进\n\n【我正在看的页面】\n页面：投石问路 · 投递（这一页的内容这次不能给你，只说在哪一页；别替 Elen 查这个模块）");
    let shown = crate::youzi::chat::path(&p, b.session_id).unwrap();
    assert_eq!(shown[0].page.as_ref().map(|x| x.label.as_str()), Some("投递：甲公司 · 产品经理"));
    assert!(shown[1].queries.is_empty()); // the page isn't a lookup
    crate::youzi::chat::finish(&p, b.run_id, b.reply_id, &crate::youzi::chat::Outcome { content: "发邮件问问。".into(), state: "completed", ..Default::default() }).unwrap();
    // a new version of the reply sends the page again
    let v = crate::youzi::chat::begin_version(&p, b.reply_id, None, "local:x", "X", &[]).unwrap();
    assert_eq!(v.request.page.as_ref().map(|x| x.label.as_str()), Some("投递：甲公司 · 产品经理"));
    crate::youzi::chat::finish(&p, v.run_id, v.reply_id, &crate::youzi::chat::Outcome { content: "再发一封。".into(), state: "completed", ..Default::default() }).unwrap();
    // a follow-up still knows the page (as an earlier lookup)
    let mut next = crate::youzi::chat::begin_run(&p, Some(b.session_id), "邮件怎么写", "local:x", "X").unwrap().request;
    next.with_lookups(|x| all().may_send(x));
    assert!(next.history[0].content.contains("### 投递：甲公司 · 产品经理"), "{}", next.history[0].content);
    assert!(next.page.is_none());
    let md = crate::youzi::export::markdown(&p, b.session_id).unwrap();
    assert!(md.contains("带着：投递：甲公司 · 产品经理"), "{md}");
}

#[test]
fn mock_model_looks_up_and_answers() {
    let system = instructions(TODAY, &all(), &[]);
    let offered: Vec<&str> = MODULES.iter().map(|m| m.tool).collect();
    let calls = mock_calls("这周该跟进哪些投递", &system, &offered);
    assert_eq!(calls.iter().map(|c| (c.name.as_str(), c.arguments.as_str())).collect::<Vec<_>>(), [("pomelo_jobs", r#"{"view":"follow_up"}"#)]);
    let calls = mock_calls("总资产这半年怎么变的", &system, &offered);
    assert_eq!(calls[0].arguments, r#"{"from":"2026-04-13","view":"assets"}"#);
    assert!(mock_calls("总资产这半年怎么变的", &system, &["pomelo_jobs"]).is_empty());
    assert!(mock_calls("你好", &system, &offered).is_empty());
    let msgs = [Msg::new("user", "钱"), Msg::tool("a", "没有查：钱来钱往的数据不发给云端模型。请在回答开头写明「钱来钱往不发给云端，这部分没看」，并提醒可以换本地模型再问。"), Msg::tool("b", "投出 4 份\n- 已投递")];
    let answer = mock_answer(&msgs);
    assert!(answer.starts_with("钱来钱往不发给云端，这部分没看。\n\n"), "{answer}");
    assert!(answer.contains("> 投出 4 份\n> - 已投递"));
}

#[test]
fn queries_stay_with_the_run_and_go_with_the_conversation() {
    let p = crate::youzi::store::tests::memory_db();
    let b = crate::youzi::chat::begin_run(&p, None, "q", "local:x", "X").unwrap();
    let c = memory_db();
    seed_jobs(&c);
    let call = ToolCall { id: "c1".into(), name: "pomelo_jobs".into(), arguments: r#"{"view":"follow_up"}"#.into() };
    let a = ask(&c, &all(), &call.name, json!({ "view": "follow_up" }));
    save_query(&p, b.run_id, 0, 1, &call, &Query::of(&a)).unwrap();
    save_query(&p, b.run_id, 1, 0, &ToolCall::default(), &Query::unsupported()).unwrap();
    let got = queries_of(&p, b.run_id).unwrap();
    assert_eq!((&got[0].q, &got[0].call), (&Query::of(&a), &call));
    assert_eq!(got[1].q.state, "unsupported");
    assert_eq!(crate::youzi::chat::path(&p, b.session_id).unwrap()[1].queries.len(), 2);
    p.execute("DELETE FROM sessions", []).unwrap();
    assert_eq!(p.query_row("SELECT count(*) FROM run_queries", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn media_resolves_each_kind_before_access_checks() {
    let c = memory_db();
    c.execute_batch("INSERT INTO books (title, status) VALUES ('书甲', 'done'); INSERT INTO films (title, status) VALUES ('影乙', 'done'); INSERT INTO games (title, status) VALUES ('游丙', 'done');").unwrap();
    for (allowed, hidden, denied) in [("books", "films", "games"), ("films", "games", "books"), ("games", "books", "films")] {
        let access = Access { cloud: true, cloud_allowed: vec![allowed.into(), hidden.into()], hidden: vec![hidden.into()], ..all() };
        let def = media_definition(&access).unwrap();
        assert_eq!(def["function"]["parameters"]["properties"]["kind"]["enum"], json!([allowed]));
        for (kind, state) in [(allowed, "ok"), (hidden, "blocked"), (denied, "blocked")] {
            let r = ask(&c, &access, MEDIA_TOOL, json!({"kind":kind,"view":"list"}));
            assert_eq!((r.state, r.module.as_deref()), (state, Some(kind)), "{}", r.text);
            assert_eq!(r.records.len(), usize::from(kind == allowed));
            assert!(r.records.iter().all(|r| r.module == kind));
            if kind == hidden { assert!(r.text.contains("隐藏了")); }
            if kind == denied { assert!(r.text.contains("不发给云端模型")); }
        }
        assert!(media_definition(&Access { cloud_allowed: vec![], ..access }).is_none());
    }
    for args in [json!({"kind":"finance","view":"list"}), json!({"view":"list"})] {
        assert_eq!(ask(&c, &all(), MEDIA_TOOL, args).state, "failed");
    }
}
