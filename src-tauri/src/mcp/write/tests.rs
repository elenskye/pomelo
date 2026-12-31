use super::*;
use crate::modules::{books, games};
use crate::records::write::{known, BOOKMARK, GOAL_FIELDS, TASK as TODO, TASK_FIELDS, WORK as MEDIA};
use crate::db::tests::temp_dir;
use crate::mcp::{recent, remote, sample, store, Server};
use crate::undo::step_back;
use crate::youzi::data;
use crate::AppState;
use std::path::Path;
use std::sync::atomic::AtomicI64;
use std::sync::Arc;

/// The app's writer without a window.
struct Undoing(Arc<AppState>);
impl Writer for Undoing {
    fn write(&self, f: &mut dyn FnMut(&Connection) -> Result<String, String>) -> Result<(), String> {
        remote::undoable(&self.0, f)
    }
}

struct Rig {
    app: Arc<AppState>,
    desk: Arc<Desk>,
    muse: Server,
    clock: Arc<AtomicI64>,
}

/// 学习 with 交开题报告; books given to MCP too (the sample's 小王子), 念念不忘 hidden.
fn rig(dir: &Path) -> Rig {
    sample(dir, true).unwrap();
    let app = Arc::new(AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), dir, crate::youzi::Mode::Mock));
    app.youzi.with_db(|c| data::set_mcp(c, "books", true, &[])).unwrap();
    let clock = Arc::new(AtomicI64::new(1_000));
    let at = clock.clone();
    let desk = Arc::new(Desk::with_clock(Undoing(app.clone()), move || at.load(Ordering::SeqCst)));
    let mut muse = Server::remote(dir.to_path_buf(), desk.clone());
    muse.for_grant("g1");
    Rig { app, desk, muse, clock }
}

fn call(s: &mut Server, name: &str, args: Value) -> (String, bool) {
    let r = s.call(name, &args.to_string());
    (r["content"][0]["text"].as_str().unwrap().to_string(), r["isError"].as_bool().unwrap())
}

fn ok(s: &mut Server, name: &str, args: Value) -> String {
    let (text, err) = call(s, name, args.clone());
    assert!(!err, "{args} → {text}");
    text
}

fn no(s: &mut Server, name: &str, args: Value) -> String {
    let (text, err) = call(s, name, args.clone());
    assert!(err, "{args} → {text}");
    text
}

/// 「…〔task 12〕…」 → 12, the first of that kind.
fn id_in(text: &str, kind: &str) -> i64 {
    text.split(&format!("〔{kind} ")).nth(1).unwrap_or_else(|| panic!("no {kind}: {text}")).split('〕').next().unwrap().parse().unwrap()
}

fn code_in(text: &str) -> String {
    text.split("confirm \"").nth(1).unwrap_or_else(|| panic!("no code: {text}")).split('"').next().unwrap().to_string()
}

/// Everything the four modules keep, as stored.
fn dump(app: &AppState) -> Vec<String> {
    app.with_db(|c| {
        let mut out = vec![];
        for t in ["todo_groups", "todo_goals", "todo_tasks", "todo_logs", "books", "films", "games", "notes", "bookmarks"] {
            let mut st = c.prepare(&format!("SELECT * FROM {t} ORDER BY id")).map_err(|e| e.to_string())?;
            let n = st.column_count();
            let rows = st.query_map([], |r| (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()).map_err(|e| e.to_string())?;
            for r in rows {
                out.push(format!("{t} {:?}", r.map_err(|e| e.to_string())?));
            }
        }
        Ok(out)
    })
    .unwrap()
}

fn undo(app: &AppState) -> Option<String> {
    step_back(app, false).unwrap().label
}

/// Runs a write that works, checks it is one undo step that takes back exactly it, and does it again (redo).
fn step(r: &mut Rig, name: &str, args: Value, label: &str) -> String {
    let before = dump(&r.app);
    let text = ok(&mut r.muse, name, args.clone());
    let after = dump(&r.app);
    assert_ne!(before, after, "{args}");
    assert_eq!(undo(&r.app).as_deref(), Some(label), "{args}");
    assert_eq!(dump(&r.app), before, "{args}");
    step_back(&r.app, true).unwrap();
    assert_eq!(dump(&r.app), after, "{args}");
    text
}

/// A write refused: nothing changed, no undo step.
fn refused(r: &mut Rig, name: &str, args: Value, says: &str) -> String {
    let before = dump(&r.app);
    let text = no(&mut r.muse, name, args.clone());
    assert!(text.contains(says), "{args} → {text}");
    assert_eq!(dump(&r.app), before);
    text
}

#[test]
fn todo_every_action_is_one_step() {
    let dir = temp_dir("muse-todo");
    let mut r = rig(&dir);
    let today = r.app.with_db(|c| todo::today(c)).unwrap();
    let t = |v: Value| v;

    let g = id_in(&step(&mut r, TODO, t(json!({ "object": "group", "action": "add", "name": "家里" })), "Muse：新分组「家里」"), "group");
    step(&mut r, TODO, json!({ "object": "group", "action": "edit", "id": g, "name": "家务" }), "Muse：改分组「家里」");
    let text = step(&mut r, TODO, json!({ "object": "goal", "action": "add", "name": "搬家", "group": "家务", "due_date": "2027-03-01", "note": "找三家比价" }), "Muse：新目标「搬家」");
    assert!(text.contains("到 2027-03-01") && text.contains("找三家比价") && text.contains("家务"), "{text}");
    let goal = id_in(&text, "goal");
    let text = step(&mut r, TODO, json!({ "object": "goal", "action": "edit", "id": goal, "status": "paused", "review": "先放一放", "clear": ["due_date"] }), "Muse：改目标「搬家」");
    assert!(text.contains("paused 暂停") && text.contains("先放一放") && !text.contains("2027-03-01"), "{text}");

    // a task by its goal's name, a subtask by its parent's
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "订搬家公司", "goal": "搬家", "due_date": "2027-02-20", "link": "https://example.com", "note": "周末" }), "Muse：新任务「订搬家公司」");
    let task = id_in(&text, "task");
    assert!(text.contains("到 2027-02-20") && text.contains("https://example.com") && text.contains(&format!("〔goal {goal}〕搬家")), "{text}");
    let sub = id_in(&step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "打电话问价", "parent": "订搬家公司" }), "Muse：新子任务「打电话问价」"), "task");
    // null is "not given"; edits leave the rest
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": task, "name": "订搬家的车", "due_date": null, "goal": null, "clear": ["note"] }), "Muse：改任务「订搬家公司」");
    assert!(text.contains("订搬家的车") && text.contains("2027-02-20") && !text.contains("周末"), "{text}");
    // the only subtask done → its parent too, and that is said
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": sub }), "Muse：完成「打电话问价」");
    assert!(text.contains("跟着变的") && text.contains(&format!("〔task {task}〕「订搬家的车」完成了")), "{text}");
    step(&mut r, TODO, json!({ "object": "task", "action": "undone", "id": sub }), "Muse：取消完成「打电话问价」");
    // moved out of the goal, into another group (its subtask along)
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": task, "group": "学习" }), "Muse：改任务「订搬家的车」");
    assert!(text.contains("学习") && !text.contains("〔goal"), "{text}");
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": task, "goal": goal.to_string() }), "Muse：改任务「订搬家的车」");
    assert!(text.contains(&format!("〔goal {goal}〕")), "{text}");
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": task, "clear": ["goal"] }), "Muse：改任务「订搬家的车」").contains("家务"));

    // repeat: done once, skipped once
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "浇花", "group": "家务", "type": "repeat", "repeat": "every:3d", "repeat_total": 5, "repeat_done": 1 }), "Muse：新任务「浇花」");
    let water = id_in(&text, "task");
    assert!(text.contains("做了 1 次") && text.contains("下一次："), "{text}");
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": water }), "Muse：完成这一次「浇花」");
    assert!(text.contains("做了 2 次") && text.contains("没完成"), "{text}");
    step(&mut r, TODO, json!({ "object": "task", "action": "skip", "id": water }), "Muse：跳过一次「浇花」");

    // check-in: today, not twice; an earlier day; taken back
    let run = id_in(&step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "跑步", "group": "家务", "type": "checkin", "repeat": "daily" }), "Muse：新任务「跑步」"), "task");
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": run }), "Muse：打卡「跑步」").contains("今天打了"));
    let before = dump(&r.app);
    assert!(ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": run })).starts_with("没有变化"));
    assert_eq!(dump(&r.app), before);
    let earlier = r.app.with_db(|c| c.query_row("SELECT date(?1, '-1 day')", [&today], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())).unwrap();
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": run, "day": earlier }), &format!("Muse：打卡「跑步」（{earlier}）")).contains("打了 2 天"));
    assert!(ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": run, "day": earlier })).starts_with("没有变化"));
    step(&mut r, TODO, json!({ "object": "task", "action": "undone", "id": run, "day": earlier }), &format!("Muse：取消打卡「跑步」（{earlier}）"));
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "undone", "id": run }), "Muse：取消打卡「跑步」").contains("打了 0 天"));

    // progress: logged until full, then reopened
    let read = id_in(&step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "看论文", "group": "学习", "type": "progress", "target": 3, "unit": "篇" }), "Muse：新任务「看论文」"), "task");
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "log", "id": read, "amount": 2 }), "Muse：记进度「看论文」 +2").contains("2 / 3 篇"));
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "log", "id": read }), "Muse：记进度「看论文」 +1");
    assert!(text.contains("已完成") && text.contains("〔log "), "{text}");

    // when it was done: at once, put right after, taken away; added as done
    let ago = |n: i64| crate::modules::common::add_days(&today, -n);
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": sub, "day": ago(1) }), &format!("Muse：完成「打电话问价」（{}）", ago(1)));
    assert!(text.contains(&format!("已完成（{}）", ago(1))) && text.contains(&format!("〔task {task}〕「订搬家的车」完成了")), "{text}");
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": sub, "day": ago(3) }), &format!("Muse：改完成日「打电话问价」 → {}", ago(3)));
    assert!(text.contains(&format!("已完成（{}）", ago(3))), "{text}");
    assert!(ok(&mut r.muse, "pomelo_read", json!({ "kind": "task", "id": task })).contains(&format!("已完成（{}）", ago(3)))); // done along with it
    assert!(ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": sub, "day": ago(3) })).starts_with("没有变化"));
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": sub, "done_date": ago(2) }), "Muse：改任务「打电话问价」").contains(&format!("已完成（{}）", ago(2))));
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": sub, "clear": ["done_date"] }), "Muse：改任务「打电话问价」").contains("没完成"));
    assert!(step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "打包", "group": "家务", "done_date": ago(1) }), "Muse：新任务「打包」").contains(&format!("已完成（{}）", ago(1))));

    // one time's day: the next date moves with it, and is said
    let hair = id_in(&step(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "理发", "group": "家务", "type": "repeat", "repeat": "after:30d" }), "Muse：新任务「理发」"), "task");
    let text = step(&mut r, TODO, json!({ "object": "task", "action": "done", "id": hair, "day": ago(5) }), &format!("Muse：完成这一次「理发」（{}）", ago(5)));
    assert!(text.contains(&format!("下一次：{}", ago(-25))), "{text}");
    let log = id_in(&text, "log");
    let text = step(&mut r, TODO, json!({ "object": "log", "action": "edit", "id": log, "day": ago(2) }), &format!("Muse：改记录「理发」{} → {}", ago(5), ago(2)));
    assert!(text.contains(&format!("〔log {log}〕{}", ago(2))) && text.contains(&format!("下一次跟着变了：{} → {}", ago(-25), ago(-28))), "{text}");
    assert!(ok(&mut r.muse, TODO, json!({ "object": "log", "action": "edit", "id": log, "day": ago(2) })).starts_with("没有变化"));
    let last = id_in(&ok(&mut r.muse, "pomelo_read", json!({ "kind": "task", "id": read })), "log");
    let text = step(&mut r, TODO, json!({ "object": "log", "action": "edit", "id": last, "day": ago(4) }), &format!("Muse：改记录「看论文」{today} → {}", ago(4)));
    assert!(text.contains("任务状态：已完成"), "{text}");
    refused(&mut r, TODO, json!({ "object": "task", "action": "edit", "id": hair, "done_date": ago(1) }), "用 done 写 day");

    // an unchanged edit leaves no step
    let before = dump(&r.app);
    assert!(ok(&mut r.muse, TODO, json!({ "object": "group", "action": "edit", "id": g, "name": "家务" })).starts_with("没有变化"));
    assert_eq!(dump(&r.app), before);
    assert_eq!(undo(&r.app), Some(format!("Muse：改记录「看论文」{today} → {}", ago(4))));
}

#[test]
fn todo_refusals_say_how_to_put_it_right() {
    let dir = temp_dir("muse-todo-no");
    let mut r = rig(&dir);
    let r = &mut r;
    ok(&mut r.muse, TODO, json!({ "object": "group", "action": "add", "name": "工作" }));
    ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "年终", "group": "工作" }));
    ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "年终", "group": "学习" }));
    let task = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "写总结", "group": "工作" })), "task");
    let add = |more: Value| {
        let mut v = json!({ "object": "task", "action": "add", "name": "新的" });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    refused(r, TODO, json!({ "object": "task", "action": "add", "group": "工作" }), "缺 name");
    refused(r, TODO, add(json!({})), "工作");
    refused(r, TODO, add(json!({ "group": "没有的" })), "有：");
    // two goals of one name: said with their ids; the group settles it
    let text = refused(r, TODO, add(json!({ "goal": "年终" })), "对得上 2 个目标");
    assert!(text.contains("〔goal ") && text.contains("工作") && text.contains("学习"), "{text}");
    ok(&mut r.muse, TODO, add(json!({ "goal": "年终", "group": "工作" })));
    // unknown fields, ones of another type, an empty text, both set and cleared
    refused(r, TODO, add(json!({ "group": "工作", "priority": 1, "icon": "x" })), "priority");
    refused(r, TODO, add(json!({ "group": "工作", "target": 3 })), "target 用不上");
    refused(r, TODO, add(json!({ "group": "工作", "type": "repeat", "repeat": "daily", "due_date": "2027-01-01" })), "due_date 用不上");
    refused(r, TODO, add(json!({ "group": "工作", "type": "repeat", "repeat": "after:3d", "repeat_total": 3 })), "repeat_total 用不上");
    refused(r, TODO, add(json!({ "group": "工作", "type": "repeat", "repeat": "每天" })), "没有写");
    refused(r, TODO, add(json!({ "group": "工作", "due_date": "2027-02-30" })), "没有写");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task, "note": "" }), "写进 clear");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task, "note": "a", "clear": ["note"] }), "只能选一个");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task, "clear": ["name"] }), "不能清空 name");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task }), "没说要改什么");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "name": "x" }), "缺 id");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": 9999, "name": "x" }), "没有写");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task, "parent": "x" }), "不能改");
    refused(r, TODO, json!({ "object": "task", "action": "log", "id": task }), "只给进度任务");
    refused(r, TODO, json!({ "object": "task", "action": "skip", "id": task }), "重复任务");
    refused(r, TODO, json!({ "object": "task", "action": "undone", "id": task, "day": "2026-01-01" }), "undone 的 day 只给");
    refused(r, TODO, json!({ "object": "task", "action": "done", "id": task, "day": "2999-01-01" }), "日期");
    refused(r, TODO, json!({ "object": "task", "action": "done", "id": task, "day": "2099-01-01" }), "不能是未来的日子");
    refused(r, TODO, json!({ "object": "task", "action": "edit", "id": task, "done_date": "2099-01-01" }), "不能是未来的日子");
    refused(r, TODO, json!({ "object": "task", "action": "done", "id": task, "day": "2026-01-01", "done_date": "2026-01-02" }), "只写 day");
    refused(r, TODO, json!({ "object": "task", "action": "undone", "id": task, "done_date": "2026-01-01" }), "done_date");
    refused(r, TODO, add(json!({ "group": "工作", "type": "repeat", "repeat": "daily", "done_date": "2026-01-01" })), "只有普通任务");
    refused(r, TODO, json!({ "object": "log", "action": "edit", "day": "2026-01-01" }), "〔log 5〕");
    refused(r, TODO, json!({ "object": "log", "action": "edit", "id": 9999, "day": "2026-01-01" }), "没有写");
    refused(r, TODO, json!({ "object": "log", "action": "add", "day": "2026-01-01" }), "只能 edit");
    refused(r, TODO, json!({ "object": "goal", "action": "done", "id": 1 }), "status 改成 done");
    refused(r, TODO, json!({ "object": "task", "action": "remove", "id": task }), "action 只能是");
    // tried last: the step on top is still the last write that worked
    assert_eq!(undo(&r.app).as_deref(), Some("Muse：新任务「新的」"));
    let log = recent(&dir, 1);
    assert_eq!((log[0].state.as_str(), log[0].via.as_deref()), ("failed", Some("muse")));
}

#[test]
fn media_adds_and_edits() {
    let dir = temp_dir("muse-media");
    let mut r = rig(&dir);
    let kind = |app: &AppState, m: &str| app.with_db(|c| Ok(crate::modules::kinds::list(c, m)?[0].name.clone())).unwrap();
    let (book_type, platform) = (kind(&r.app, "books"), kind(&r.app, games::PLATFORMS));

    let text = step(&mut r, MEDIA, json!({ "kind": "book", "action": "add", "title": "长夜", "creator": "林小柚", "country": "中国", "type": book_type, "status": "done", "rating": 4, "year": "2024", "note": "冬天读的", "again": [{ "year": "2025", "rating": 5 }] }), "Muse：新书《长夜》");
    for has in ["林小柚", "中国", book_type.as_str(), "done", "4 星", "2024", "冬天读的", "2025 5 星"] {
        assert!(text.contains(has), "{has}: {text}");
    }
    let id = id_in(&text, "book");
    let text = step(&mut r, MEDIA, json!({ "kind": "book", "action": "edit", "id": id, "again_add": { "year": "2026" }, "clear": ["rating", "note"] }), "Muse：改书《长夜》");
    assert!(text.contains("2025 5 星、2026") && !text.contains("4 星") && !text.contains("冬天读的"), "{text}");
    assert!(!step(&mut r, MEDIA, json!({ "kind": "book", "action": "edit", "id": id, "clear": ["again", "type"] }), "Muse：改书《长夜》").contains("重读"));

    let film = id_in(&step(&mut r, MEDIA, json!({ "kind": "film", "action": "add", "title": "海边", "creator": "某导演" }), "Muse：新影视《海边》"), "film");
    // done without a year: the module fills this year in, and the answer shows it
    assert!(step(&mut r, MEDIA, json!({ "kind": "film", "action": "edit", "id": film, "status": "done" }), "Muse：改影视《海边》").contains("完成年份：20"));

    let text = step(&mut r, MEDIA, json!({ "kind": "game", "action": "add", "title": "山谷", "platform": platform, "status": "doing" }), "Muse：新游戏《山谷》");
    assert!(text.contains(&platform), "{text}");
    let game = id_in(&text, "game");
    // a game's rename is followed by the links to it, in the same step
    r.app.with_db(|c| c.execute("INSERT INTO notes (content) VALUES ('在玩 [[玩物有志/山谷]]')", []).map_err(|e| e.to_string())).unwrap();
    step(&mut r, MEDIA, json!({ "kind": "game", "action": "edit", "id": game, "title": "新山谷" }), "Muse：改游戏《山谷》");
    assert!(dump(&r.app).iter().any(|l| l.contains("玩物有志/新山谷")));

    // one of that name is there: added all the same, and said
    let text = step(&mut r, MEDIA, json!({ "kind": "book", "action": "add", "title": "小王子" }), "Muse：新书《小王子》");
    assert!(text.contains("本来就有同名的"), "{text}");

    let r = &mut r;
    refused(r, MEDIA, json!({ "kind": "book", "action": "add", "title": "x", "type": "没有的类型" }), &book_type);
    refused(r, MEDIA, json!({ "kind": "book", "action": "add", "title": "x", "platform": platform }), "platform");
    refused(r, MEDIA, json!({ "kind": "game", "action": "add", "title": "x", "creator": "y" }), "creator");
    refused(r, MEDIA, json!({ "kind": "game", "action": "edit", "id": game, "status": "unmarked" }), "status 只能是");
    refused(r, MEDIA, json!({ "kind": "book", "action": "edit", "id": id, "rating": 9 }), "没有写");
    refused(r, MEDIA, json!({ "kind": "book", "action": "edit", "id": id, "again": [{ "when": "2025" }] }), "again 里只能写");
    refused(r, MEDIA, json!({ "kind": "book", "action": "edit", "id": id, "again": [] }), "写进 clear");
    refused(r, MEDIA, json!({ "kind": "book", "action": "add" }), "缺 title");
    refused(r, MEDIA, json!({ "action": "add", "title": "x" }), "缺 kind");
}

#[test]
fn deleting_asks_first_then_takes_exactly_that() {
    let dir = temp_dir("muse-delete");
    let mut r = rig(&dir);
    let goal = id_in(&ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "旅行", "group": "学习" })), "goal");
    let task = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "订票", "goal": "旅行" })), "task");
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "选座", "parent": task.to_string() }));
    let run = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "背单词", "goal": "旅行", "type": "checkin", "repeat": "daily" })), "task");
    let log = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": run })), "log");
    let book = r.app.with_db(|c| Ok(books::list(c)?[0].id)).unwrap();

    // asked: everything that goes is named and counted, nothing is gone, no step
    let before = dump(&r.app);
    let items = json!([{ "kind": "book", "id": book }, { "kind": "task", "id": task }, { "kind": "goal", "id": goal }]);
    let text = ok(&mut r.muse, DELETE, json!({ "items": items }));
    for has in ["还没有删除", "目标「旅行」", "3 个任务（3 个没完成）", "1 条记录", "「订票」", "「选座」", "「背单词」", "《小王子》"] {
        assert!(text.contains(has), "{has}: {text}");
    }
    // the task inside the goal isn't listed again
    assert!(!text.contains(&format!("〔task {task}〕")), "{text}");
    assert_eq!(dump(&r.app), before);
    let code = code_in(&text);

    // confirmed (in another order): all of it, one step, taken back whole
    let text = ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "goal", "id": goal }, { "kind": "book", "id": book }, { "kind": "task", "id": task }], "confirm": code }));
    assert!(text.starts_with("已删除"), "{text}");
    let gone = dump(&r.app);
    assert!(!gone.iter().any(|l| l.contains("旅行") || l.contains("订票") || l.contains("选座") || l.contains("背单词") || l.contains("小王子")));
    assert!(gone.iter().any(|l| l.contains("交开题报告")));
    assert_eq!(undo(&r.app).as_deref(), Some("Muse：删除「旅行」等 2 条"));
    assert_eq!(dump(&r.app), before);

    // the code is used up, even with everything back
    let again = json!({ "items": items, "confirm": code });
    refused(&mut r, DELETE, again, "已经用过");

    // one log; a whole group
    let code = code_in(&ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "log", "id": log }] })));
    ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "log", "id": log }], "confirm": code }));
    let group = r.app.with_db(|c| Ok(todo::groups(c)?[0].id)).unwrap();
    let text = ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "group", "id": group }] }));
    assert!(text.contains("1 个目标") && text.contains("4 个任务"), "{text}");
    let before = dump(&r.app);
    ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "group", "id": group }], "confirm": code_in(&text) }));
    assert!(!dump(&r.app).iter().any(|l| l.starts_with("todo_")));
    undo(&r.app);
    assert_eq!(dump(&r.app), before);

    let states: Vec<String> = recent(&dir, 50).into_iter().filter(|e| e.tool == DELETE).map(|e| e.state).collect();
    assert_eq!(states, ["deleted", "asked", "deleted", "asked", "failed", "deleted", "asked"]);
}

#[test]
fn a_code_is_for_that_moment_that_client_those_items() {
    let dir = temp_dir("muse-code");
    let mut r = rig(&dir);
    let goal = id_in(&ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "旅行", "group": "学习" })), "goal");
    let task = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "订票", "goal": "旅行" })), "task");
    let one = json!([{ "kind": "goal", "id": goal }]);
    let ask = |r: &mut Rig| code_in(&ok(&mut r.muse, DELETE, json!({ "items": one })));
    let with = |code: &str| json!({ "items": one, "confirm": code });

    refused(&mut r, DELETE, with("abc123abc123"), "确认码不对");
    refused(&mut r, DELETE, json!({ "items": one, "confirm": "" }), "没有删除");
    // ten minutes, not a second more; a clock set back doesn't lengthen it
    let code = ask(&mut r);
    r.clock.fetch_add(CODE_LIFE, Ordering::SeqCst);
    refused(&mut r, DELETE, with(&code), "过期");
    let code = ask(&mut r);
    r.clock.fetch_sub(5, Ordering::SeqCst);
    refused(&mut r, DELETE, with(&code), "过期");

    // another sign-in's: no code there, and still good for its own
    let code = ask(&mut r);
    let mut other = Server::remote(dir.to_path_buf(), r.desk.clone());
    other.for_grant("g2");
    let before = dump(&r.app);
    assert!(no(&mut other, DELETE, with(&code)).contains("确认码不对"));
    assert_eq!(dump(&r.app), before);
    // other items than asked about: refused, and the code is spent
    refused(&mut r, DELETE, json!({ "items": [{ "kind": "goal", "id": goal }, { "kind": "task", "id": 1 }], "confirm": code }), "不一样");
    refused(&mut r, DELETE, with(&code), "已经用过");

    // changed since: a task joined; a name changed; one deep inside. Listed anew each time, with a new code
    for change in [
        json!({ "object": "task", "action": "add", "name": "带伞", "goal": "旅行" }),
        json!({ "object": "goal", "action": "edit", "id": goal, "name": "去海边" }),
        json!({ "object": "task", "action": "edit", "id": task, "note": "靠窗" }),
    ] {
        let code = ask(&mut r);
        ok(&mut r.muse, TODO, change.clone());
        let before = dump(&r.app);
        let text = ok(&mut r.muse, DELETE, with(&code));
        assert!(text.contains("没有删除") && text.contains("变了"), "{change}: {text}");
        assert_eq!(dump(&r.app), before, "{change}");
        assert_ne!(code_in(&text), code);
        assert_eq!(recent(&dir, 1)[0].state, "asked");
    }
    // gone meanwhile (deleted in Pomelo): an error, nothing else touched
    let code = ask(&mut r);
    r.app.with_undo("删除目标", |c| todo::delete_goal(c, goal)).unwrap();
    refused(&mut r, DELETE, with(&code), "没有删除");
    undo(&r.app);

    // only so many kept: the oldest falls out
    let first = ask(&mut r);
    for _ in 0..CODES {
        ask(&mut r);
    }
    refused(&mut r, DELETE, with(&first), "确认码不对");
    // stopped: no code left, nothing written
    let code = ask(&mut r);
    r.desk.shut();
    refused(&mut r, DELETE, with(&code), "没开云端 MCP");
    refused(&mut r, TODO, json!({ "object": "group", "action": "add", "name": "x" }), "没开云端 MCP");
}

#[test]
fn the_switches_govern_writing() {
    let dir = temp_dir("muse-gate");
    let mut r = rig(&dir);
    let book = r.app.with_db(|c| Ok(books::list(c)?[0].id)).unwrap();
    let task = r.app.with_db(|c| Ok(todo::tasks(c, Some(todo::groups(c)?[0].id), None)?[0].id)).unwrap();
    let both = json!([{ "kind": "book", "id": book }, { "kind": "task", "id": task }]);
    let code = code_in(&ok(&mut r.muse, DELETE, json!({ "items": both })));

    // 书单 not given to MCP any more: not written, not deleted (a code got before doesn't help), not listed or read
    r.app.youzi.with_db(|c| data::set_mcp(c, "books", false, &[])).unwrap();
    refused(&mut r, MEDIA, json!({ "kind": "book", "action": "edit", "id": book, "rating": 3 }), "不发给 MCP");
    refused(&mut r, MEDIA, json!({ "kind": "book", "action": "add", "title": "x" }), "不发给 MCP");
    let text = refused(&mut r, DELETE, json!({ "items": both, "confirm": code }), "不发给 MCP");
    assert!(!text.contains("小王子"), "{text}");
    refused(&mut r, DELETE, json!({ "items": [{ "kind": "book", "id": book }] }), "不发给 MCP");
    assert_eq!(recent(&dir, 1)[0].state, "blocked");
    let (text, _) = call(&mut r.muse, "pomelo_read", json!({ "kind": "book", "id": book }));
    assert!(text.contains("没有读") && !text.contains("小王子"), "{text}");
    ok(&mut r.muse, MEDIA, json!({ "kind": "film", "action": "add", "title": "海边" }));

    // hidden: nor that
    r.app.with_db(|c| crate::settings::set(c, data::HIDDEN_KEY, &json!(["todo", "films"]))).unwrap();
    refused(&mut r, TODO, json!({ "object": "task", "action": "done", "id": task }), "隐藏了");
    refused(&mut r, MEDIA, json!({ "kind": "film", "action": "add", "title": "x" }), "隐藏了");
    refused(&mut r, DELETE, json!({ "items": [{ "kind": "task", "id": task }] }), "隐藏了");
    let tools = r.muse.handle(&json!({ "id": 1, "method": "tools/list" })).unwrap();
    let list = tools["result"]["tools"].as_array().unwrap();
    assert!(!list.iter().any(|t| t["name"] == TODO));
    assert_eq!(list.iter().find(|t| t["name"] == MEDIA).unwrap()["inputSchema"]["properties"]["kind"]["enum"], json!(["game"]));
    assert_eq!(list.iter().find(|t| t["name"] == DELETE).unwrap()["inputSchema"]["properties"]["kind"]["enum"], json!(["game", "bookmark"]));

    // the switch off: nothing, and the codes are gone when it is on again
    r.app.with_db(|c| crate::settings::set(c, data::HIDDEN_KEY, &json!([]))).unwrap();
    let one = json!([{ "kind": "task", "id": task }]);
    let code = code_in(&ok(&mut r.muse, DELETE, json!({ "items": one })));
    r.app.youzi.with_db(|c| store::pref_set(c, REMOTE, &false)).unwrap();
    refused(&mut r, DELETE, json!({ "items": one, "confirm": code }), "没开云端 MCP");
    r.app.youzi.with_db(|c| store::pref_set(c, REMOTE, &true)).unwrap();
    refused(&mut r, DELETE, json!({ "items": one, "confirm": code }), "确认码不对");
}

#[test]
fn the_ids_read_are_the_ones_written() {
    let dir = temp_dir("muse-ids");
    let mut r = rig(&dir);
    ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "旅行", "group": "学习" }));
    let trip = id_in(&ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "订票", "goal": "旅行" })), "task");
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "选座", "parent": "订票" }));
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": trip }));
    ok(&mut r.muse, TODO, json!({ "object": "group", "action": "add", "name": "空的" }));

    // today's view, the search and the media list each say kind and id
    let today = ok(&mut r.muse, "pomelo_todo", json!({ "view": "today" }));
    let task = id_in(&today, "task");
    assert!(today.contains("交开题报告"), "{today}");
    let found = ok(&mut r.muse, "pomelo_search", json!({ "query": "开题报告" }));
    assert!(found.contains(&format!("[1] 〔task {task}〕")), "{found}");
    let list = ok(&mut r.muse, "pomelo_media", json!({ "kind": "books", "view": "list" }));
    let book = id_in(&list, "book");
    // read in full, by the number and by kind and id
    let by_n = ok(&mut r.muse, "pomelo_read", json!({ "n": 1 }));
    let by_id = ok(&mut r.muse, "pomelo_read", json!({ "kind": "task", "id": task }));
    assert!(by_n.contains(&by_id) && by_id.contains("〔group "), "{by_n}\n{by_id}");
    assert!(ok(&mut r.muse, "pomelo_read", json!({ "kind": "book", "id": book })).contains("小王子"));
    no(&mut r.muse, "pomelo_read", json!({ "kind": "task", "id": 9999 }));
    no(&mut r.muse, "pomelo_read", json!({ "kind": "task" }));
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "edit", "id": task, "note": "改过" }));
    ok(&mut r.muse, MEDIA, json!({ "kind": "book", "action": "edit", "id": book, "rating": 5 }));

    // the tree reaches what no view shows: an empty group, a done task and its subtask
    let tree = ok(&mut r.muse, "pomelo_todo", json!({ "view": "tree" }));
    assert!(tree.contains("空的") && tree.contains("〔goal ") && tree.contains("〔group "), "{tree}");
    let inside = ok(&mut r.muse, "pomelo_todo", json!({ "view": "tree", "goal": "旅行" }));
    assert!(inside.contains(&format!("- 〔task {trip}〕[x] 订票")) && inside.contains("  - 〔task "), "{inside}");
    assert!(ok(&mut r.muse, "pomelo_todo", json!({ "view": "tree", "group": "学习" })).contains("[ ] 交开题报告"));
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "浇花", "group": "学习", "type": "repeat", "repeat": "daily" }));
    assert!(ok(&mut r.muse, "pomelo_todo", json!({ "view": "tree", "group": "学习" })).contains("，下一次 20"));
    no(&mut r.muse, "pomelo_todo", json!({ "view": "tree", "group": "没有的" }));

    // an Agent on this Mac gets none of it: no ids, no tree, no write tool, by name neither
    let mut local = Server::new(dir.to_path_buf());
    let text = ok(&mut local, "pomelo_todo", json!({ "view": "today" }));
    assert!(text.contains("交开题报告") && !text.contains('〔'), "{text}");
    assert!(!ok(&mut local, "pomelo_search", json!({ "query": "开题报告" })).contains('〔'));
    let before = dump(&r.app);
    for name in [TODO, MEDIA, DELETE] {
        assert!(no(&mut local, name, json!({ "object": "group", "action": "add", "name": "x" })).contains("没有叫"));
    }
    assert_eq!(dump(&r.app), before);
    let listed = |s: &mut Server| s.handle(&json!({ "id": 1, "method": "tools/list" })).unwrap()["result"]["tools"].as_array().unwrap().clone();
    assert!(listed(&mut local).iter().all(|t| t["annotations"]["readOnlyHint"] == true && !is(t["name"].as_str().unwrap())));
    let todo_views = |s: &mut Server| listed(s).iter().find(|t| t["name"] == "pomelo_todo").unwrap()["inputSchema"]["properties"]["view"]["enum"].to_string();
    assert!(!todo_views(&mut local).contains("tree") && todo_views(&mut r.muse).contains("tree"));
    assert!(local.handle(&json!({ "id": 1, "method": "initialize" })).unwrap()["result"]["instructions"].as_str().unwrap().contains("只读"));

    // Muse's list: only the delete says it destroys
    let muse = listed(&mut r.muse);
    let hint = |name: &str, k: &str| muse.iter().find(|t| t["name"] == name).unwrap()["annotations"][k].clone();
    for name in [TODO, MEDIA] {
        assert_eq!((hint(name, "readOnlyHint"), hint(name, "destructiveHint"), hint(name, "openWorldHint")), (json!(false), json!(false), json!(false)));
    }
    assert_eq!((hint(DELETE, "readOnlyHint"), hint(DELETE, "destructiveHint")), (json!(false), json!(true)));
    assert_eq!(hint("pomelo_todo", "readOnlyHint"), true);
    let told = r.muse.handle(&json!({ "id": 1, "method": "initialize" })).unwrap();
    assert!(!told["result"]["instructions"].as_str().unwrap().contains("只读"));
}

#[test]
fn every_field_offered_is_taken() {
    // the schemas and what `run` accepts are written apart: each property of a tool is known to some action
    let dir = temp_dir("muse-fields");
    let r = rig(&dir);
    let access = r.app.with_db(|c| r.app.youzi.with_db(|y| Ok(access(c, y)))).unwrap();
    let tools = tools(&access);
    let props = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap()["inputSchema"]["properties"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let taken: Vec<&str> = known(TASK_FIELDS, &["id", "group", "goal", "parent", "amount", "day", "clear"]).into_iter().chain(known(GOAL_FIELDS, &[])).collect();
    for p in props(TODO) {
        assert!(taken.contains(&p.as_str()), "{p}");
    }
    assert!(taken.iter().all(|t| props(TODO).iter().any(|p| p == t)));
}

/// Found in review: odd dates and counts, a day's several logs, a number that is a name too, long lists.
#[test]
fn odd_tasks_are_said_not_guessed() {
    let dir = temp_dir("muse-odd");
    let mut r = rig(&dir);
    let today = r.app.with_db(|c| todo::today(c)).unwrap();
    let day = |n: i64| crate::modules::common::add_days(&today, n);
    let g = id_in(&ok(&mut r.muse, TODO, json!({ "object": "group", "action": "add", "name": "家务" })), "group");
    let add = |r: &mut Rig, more: Value| {
        let mut v = json!({ "object": "task", "action": "add", "group": "家务" });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        id_in(&ok(&mut r.muse, TODO, v), "task")
    };
    // the length of a date alone isn't one; a series that would run past any year has no last date
    let weekly = add(&mut r, json!({ "name": "扫除", "type": "checkin", "repeat": format!("weekly:{}", crate::modules::common::weekday(&day(-1))) }));
    refused(&mut r, TODO, json!({ "object": "task", "action": "done", "id": weekly, "day": "2026-1-001" }), "格式不对");
    add(&mut r, json!({ "name": "很久", "type": "repeat", "repeat": "every:365d", "repeat_total": 10000 }));
    // today isn't its day: no more than another day could be
    refused(&mut r, TODO, json!({ "object": "task", "action": "done", "id": weekly }), "这天不用打卡");
    // two logs of its time as a 进度任务: not both at once
    let read = add(&mut r, json!({ "name": "看书", "type": "progress", "target": 90 }));
    for n in [2, 3] {
        ok(&mut r.muse, TODO, json!({ "object": "task", "action": "log", "id": read, "amount": n }));
    }
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "edit", "id": read, "type": "checkin", "repeat": "daily" }));
    let text = refused(&mut r, TODO, json!({ "object": "task", "action": "undone", "id": read }), "有 2 条记录");
    assert!(text.contains("+2") && text.contains("+3"), "{text}");
    // a series done to its number isn't opened for one more
    let once = add(&mut r, json!({ "name": "换滤芯", "type": "repeat", "repeat": "every:3d", "repeat_total": 1 }));
    assert!(ok(&mut r.muse, TODO, json!({ "object": "task", "action": "done", "id": once })).contains("已完成"));
    refused(&mut r, TODO, json!({ "object": "task", "action": "undone", "id": once }), "已经做满 1 次");
    // a goal called by another's number: which one is asked
    let first = id_in(&ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": "旅行", "group": "家务" })), "goal");
    ok(&mut r.muse, TODO, json!({ "object": "goal", "action": "add", "name": first.to_string(), "group": "家务" }));
    refused(&mut r, TODO, json!({ "object": "task", "action": "add", "name": "订票", "goal": first.to_string() }), "对得上 2 个目标");
    ok(&mut r.muse, TODO, json!({ "object": "task", "action": "add", "name": "订票", "goal": format!("〔goal {first}〕") }));
    // all that goes with a group is listed, whatever its number
    for n in 0..35 {
        add(&mut r, json!({ "name": format!("第{n}件") }));
    }
    let text = ok(&mut r.muse, DELETE, json!({ "items": [{ "kind": "group", "id": g }] }));
    assert!((0..35).all(|n| text.contains(&format!("「第{n}件」"))), "{text}");
}

/// Ended already: 「done」 again without a day changes nothing, with one it moves the day; a 打卡's day is a check there, so
/// its 完成日 goes through done_date, and it says so.
#[test]
fn what_is_done_keeps_its_day() {
    let dir = temp_dir("muse-done-again");
    let mut r = rig(&dir);
    let today = r.app.with_db(|c| todo::today(c)).unwrap();
    let ago = |n: i64| crate::modules::common::add_days(&today, -n);
    let add = |r: &mut Rig, more: Value| {
        let mut v = json!({ "action": "add", "group": "学习" });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        id_in(&ok(&mut r.muse, TODO, v), "task")
    };
    let filter = add(&mut r, json!({ "name": "换滤芯", "type": "repeat", "repeat": "every:3d", "repeat_total": 1 }));
    ok(&mut r.muse, TODO, json!({ "action": "done", "id": filter, "day": ago(9) }));
    let read = add(&mut r, json!({ "name": "看书", "type": "progress", "target": 1 }));
    ok(&mut r.muse, TODO, json!({ "action": "log", "id": read, "day": ago(9) }));
    let run = add(&mut r, json!({ "name": "晨跑", "type": "checkin", "repeat": "daily", "start_date": ago(9), "due_date": ago(8) }));
    ok(&mut r.muse, TODO, json!({ "action": "done", "id": run, "day": ago(9) }));
    r.app.with_db(|c| todo::close_ended(c, &today).map(|_| ())).unwrap(); // over, a day missed
    let before = dump(&r.app);
    for id in [filter, read, run] {
        assert!(ok(&mut r.muse, TODO, json!({ "action": "done", "id": id })).starts_with("没有变化"));
    }
    assert_eq!(dump(&r.app), before);
    // the day it was checked, one after its last
    for day in [ago(9), ago(5)] {
        refused(&mut r, TODO, json!({ "action": "done", "id": run, "day": day }), "用 edit 写 done_date");
    }
    assert!(step(&mut r, TODO, json!({ "action": "edit", "id": run, "done_date": ago(5) }), "Muse：改任务「晨跑」").contains(&format!("已完成（{}）", ago(5))));
    // a day missed is still filled in
    assert!(step(&mut r, TODO, json!({ "action": "done", "id": run, "day": ago(8) }), &format!("Muse：打卡「晨跑」（{}）", ago(8))).contains("打了 2 天"));
}

/// 断开 while its request runs: that one writes nothing, nor does its code.
#[test]
fn a_revoked_sign_in_writes_nothing_more() {
    let dir = temp_dir("muse-revoked");
    let mut r = rig(&dir);
    r.desk.revoke("another");
    ok(&mut r.muse, TODO, json!({ "object": "group", "action": "add", "name": "家务" }));
    r.desk.revoke("g1");
    refused(&mut r, TODO, json!({ "object": "group", "action": "add", "name": "工作" }), "断开了这次连接");
}

#[test]
fn bookmarks_are_written_and_the_old_names_still_work() {
    let dir = temp_dir("muse-bookmarks");
    let mut r = rig(&dir);
    r.app.youzi.with_db(|c| data::set_mcp(c, "bookmarks", true, &[])).unwrap();
    let work = id_in(&step_bookmark(&mut r, json!({ "object": "folder", "action": "add", "title": "工作" }), "Muse：新文件夹「工作」"), "bookmark");
    let text = step_bookmark(&mut r, json!({ "action": "add", "url": "github.com", "title": "GitHub", "folder": "工作" }), "Muse：新网址「GitHub」");
    let link = id_in(&text, "bookmark");
    assert!(text.contains("https://github.com") && text.contains("在：工作"), "{text}");
    assert!(ok(&mut r.muse, BOOKMARK, json!({ "action": "add", "url": "https://github.com/", "folder": "工作" })).contains("本来就有"));
    step_bookmark(&mut r, json!({ "action": "edit", "id": link, "home": true }), "Muse：改网址「GitHub」");
    // seen with the ids to write by, the tree's indents kept
    let text = ok(&mut r.muse, "pomelo_bookmarks", json!({ "view": "tree" }));
    assert!(text.contains(&format!("- 〔bookmark {work}〕文件夹「工作」\n  - 〔bookmark {link}〕GitHub")), "{text}");
    assert!(ok(&mut r.muse, "pomelo_read", json!({ "kind": "bookmark", "id": link })).contains("首页：放着"));
    refused(&mut r, BOOKMARK, json!({ "action": "edit", "id": link, "find": "GitHub", "title": "x" }), "用不了：find");
    // the names before 2.2.7
    ok(&mut r.muse, "pomelo_update_todo", json!({ "object": "task", "action": "add", "name": "买菜", "group": "学习" }));
    ok(&mut r.muse, "pomelo_update_media", json!({ "kind": "game", "action": "add", "title": "山谷" }));
    r.app.youzi.with_db(|c| data::set_mcp(c, "bookmarks", false, &[])).unwrap();
    assert!(call(&mut r.muse, BOOKMARK, json!({ "action": "edit", "id": link, "title": "x" })).0.contains("不发给 MCP"));
}

fn step_bookmark(r: &mut Rig, args: Value, label: &str) -> String {
    step(r, BOOKMARK, args, label)
}
