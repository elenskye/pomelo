//! The mock model's lookups (dev builds, tests; mockIpc.ts mirrors it).

use super::*;

/// Which lookups the mock model makes for a question (only among `offered` tools).
pub fn mock_calls(question: &str, system: &str, offered: &[&str]) -> Vec<ToolCall> {
    // Rater 复盘 · 记录: what the user said goes into the table
    use super::super::assistants::rater::record;
    if offered.contains(&record::TOOL) {
        if let Some(args) = record::mock_fill(question, system) {
            return vec![ToolCall { id: "mock0".into(), name: record::TOOL.into(), arguments: args.to_string() }];
        }
    }
    // the 记忆本 (main conversation): 「记住…」, 「忘掉…」, 「整理一下记忆」
    let memo = super::super::memory::mock_calls(question, system, offered);
    if !memo.is_empty() {
        return memo.into_iter().enumerate().map(|(i, (name, args))| ToolCall { id: format!("mock{i}"), name: name.into(), arguments: args.to_string() }).collect();
    }
    // 委派: 「委派 / 交给…」 hands translations, a disk look, a Worker task to the background
    let delegated: Vec<Value> = if offered.contains(&super::super::delegate::TOOL) { super::super::delegate::mock_calls(question) } else { vec![] };
    if !delegated.is_empty() {
        return delegated.into_iter().enumerate().map(|(i, args)| ToolCall { id: format!("mock{i}"), name: super::super::delegate::TOOL.into(), arguments: args.to_string() }).collect();
    }
    let today = system.split("今天是 ").nth(1).map(|s| s.chars().take(10).collect::<String>()).filter(|d| common::check_date(&Some(d.clone()), "").is_ok());
    let Some(today) = today else { return vec![] };
    let has = |words: &[&str]| words.iter().any(|w| question.contains(w));
    // a skill the question asks for, or 「查一下《X》」 (skills/)
    let skilled: Vec<(&str, Value)> = super::super::skills::mock_calls(question, system).into_iter().filter(|(n, _)| offered.contains(n)).collect();
    if !skilled.is_empty() {
        return skilled.into_iter().enumerate().map(|(i, (name, args))| ToolCall { id: format!("mock{i}"), name: name.into(), arguments: args.to_string() }).collect();
    }
    // 自己做 (定时任务, 打开页面) and 往知识库加, before 「提醒我」 makes a task
    let own: Vec<(&str, Value)> = super::super::own::mock_calls(question, offered, &today).into_iter().chain(super::super::act::kb::mock_call(question).filter(|_| offered.contains(&super::super::act::kb::TOOL)).map(|v| (super::super::act::kb::TOOL, v))).chain(super::super::act::side::mock_call(question).filter(|_| offered.contains(&super::super::act::side::TOOL)).map(|v| (super::super::act::side::TOOL, v))).collect();
    if !own.is_empty() {
        return own.into_iter().enumerate().map(|(i, (name, args))| ToolCall { id: format!("mock{i}"), name: name.into(), arguments: args.to_string() }).collect();
    }
    let mut want: Vec<(&str, Value)> = super::super::act::mock_calls(question, system, &today);
    if !want.is_empty() {
        // something to write: only that (nothing when its module isn't offered)
        return want
            .into_iter()
            .filter(|(n, _)| offered.contains(n))
            .enumerate()
            .map(|(i, (name, args))| ToolCall { id: format!("mock{i}"), name: name.into(), arguments: args.to_string() })
            .collect();
    }
    if has(&["跟进"]) {
        want.push(("pomelo_jobs", json!({ "view": "follow_up" })));
    } else if has(&["进展"]) {
        want.push(("pomelo_jobs", json!({ "view": "moves" })));
    } else if has(&["漏斗", "投递"]) {
        want.push(("pomelo_jobs", json!({ "view": "stats" })));
    }
    if has(&["资产"]) {
        want.push(("pomelo_finance", json!({ "view": "assets", "from": common::add_days(&today, -182) })));
    } else if has(&["花", "支出", "钱"]) {
        want.push(("pomelo_finance", json!({ "view": "entries", "flow": "out" })));
    }
    if has(&["拖", "没动"]) {
        want.push(("pomelo_todo", json!({ "view": "stuck" })));
    } else if has(&["待办", "做完", "任务"]) {
        want.push(("pomelo_todo", json!({ "view": if question.contains("今天") { "today" } else { "done" } })));
    }
    let works = if has(&["推荐"]) { json!({ "view": "taste" }) } else { json!({ "view": "list", "status": "done" }) };
    if has(&["书"]) {
        let mut args = works.clone();
        args["kind"] = json!("books");
        want.push((MEDIA_TOOL, args));
    }
    if has(&["电影", "剧", "片"]) {
        let mut args = works.clone();
        args["kind"] = json!("films");
        want.push((MEDIA_TOOL, args));
    }
    if has(&["游戏"]) {
        let mut args = works;
        args["kind"] = json!("games");
        want.push((MEDIA_TOOL, args));
    }
    if has(&["画"]) {
        want.push(("pomelo_drawing", json!({ "view": "courses" })));
    }
    if has(&["生日", "礼物"]) {
        want.push(("pomelo_days", json!({ "view": "list", "kind": "birthday" })));
    } else if has(&["纪念日", "证件", "到期", "日子"]) {
        want.push(("pomelo_days", json!({ "view": "soon" })));
    }
    if has(&["出门", "行李", "漏带"]) {
        want.push(("pomelo_packing", json!({ "view": "trip" })));
    }
    if has(&["清单"]) {
        want.push((LISTS_TOOL, json!({ "view": "lists" })));
    }
    if has(&["进度"]) {
        want.push((PROGRESS_TOOL, json!({ "view": "overview" })));
    }
    if has(&["文章"]) {
        want.push(("pomelo_articles", json!({ "view": "recent" })));
    }
    if has(&["记过", "关于", "提到过"]) {
        // 「我关于租房记过什么」: search across modules for what follows 关于 (else the question)
        let topic = question.split("关于").nth(1).map(|s| s.split(['记', '的', '？', '?']).next().unwrap_or("").trim().to_string()).filter(|s| !s.is_empty());
        want.push((super::super::cite::SEARCH, json!({ "query": topic.unwrap_or_else(|| question.trim().to_string()) })));
    } else if has(&["笔记"]) {
        want.push(("pomelo_notes", json!({ "view": "recent" })));
    }
    want.into_iter()
        .filter(|(n, _)| offered.contains(n))
        .enumerate()
        .map(|(i, (name, args))| ToolCall { id: format!("mock{i}"), name: name.into(), arguments: args.to_string() })
        .collect()
}

/// The mock model's answer from this turn's results.
pub fn mock_answer(messages: &[Msg]) -> String {
    let results: Vec<&str> = messages.iter().rev().take_while(|m| m.role == "tool").map(|m| m.content.as_str()).collect::<Vec<_>>().into_iter().rev().collect();
    let mut out = String::new();
    let starts: Vec<String> = results.iter().filter_map(|r| r.split("请在回答开头写明「").nth(1).and_then(|s| s.split('」').next()).map(|s| format!("{s}。"))).collect();
    for s in &starts {
        out.push_str(s);
    }
    if !starts.is_empty() {
        out.push_str("\n\n");
    }
    if let Some(filled) = results.iter().find(|r| r.starts_with(super::super::assistants::rater::record::FILLED)) {
        return if filled.contains("已标为填好") { "这是开发版的**模拟回答**：表填好了，看一遍没问题就保存。".into() } else { "这是开发版的**模拟回答**：记下了。还问了别的吗？说「就这些」我就把表标成填好。".into() };
    }
    // 自己做 (定时任务, 打开页面): say what was done; a call missing something without 问我: ask in the reply
    let did: Vec<&str> = results.iter().filter(|r| ["已新建", "已修改", "已打开", "已关掉", "已删除", "已在窗口里打开"].iter().any(|w| r.starts_with(w))).map(|r| r.split('。').next().unwrap_or(r)).collect();
    if !did.is_empty() {
        return format!("{out}这是开发版的**模拟回答**：{}。", did.join("；"));
    }
    if let Some(m) = results.iter().find_map(|r| r.strip_prefix(super::super::tools::MISSING)) {
        return format!("{out}这是开发版的**模拟回答**：还差{}，你说一下？", m.split('。').next().unwrap_or(""));
    }
    // the file toolboxes: written at the reply's end, or held for a click
    if let Some(r) = results.iter().find(|r| r.contains("改好了：") || r.contains("新建好了：")) {
        let what = if r.contains("新建好了：") { "新建好了" } else { "改好了" };
        return format!("{out}这是开发版的**模拟回答**：{what}，不对就点下面卡片上的撤销。");
    }
    if results.iter().any(|r| r.contains("这次不直接改") || r.contains("这次不直接存")) {
        return format!("{out}这是开发版的**模拟回答**：这个文件现在不能直接改，改动放进下面的卡片了，你确认后才写。");
    }
    let carded = results.iter().filter(|r| r.starts_with("已放进确认卡片")).count();
    let failed: Vec<&str> = results.iter().filter_map(|r| r.strip_prefix("没放进卡片：")).collect();
    if carded + failed.len() > 0 {
        if carded > 0 {
            out.push_str(&format!("这是开发版的**模拟回答**：{carded} 条已放进下面的确认卡片，看一下没问题就点「确认」。"));
        }
        for f in failed {
            out.push_str(&format!("\n\n有一条没放进去：{f}"));
        }
        return out;
    }
    let read: Vec<&&str> = results.iter().filter(|r| !r.starts_with("没有查") && !r.starts_with("没有提议")).collect();
    if read.is_empty() {
        out.push_str("这是开发版的**模拟回答**。");
        return out;
    }
    // search results: cite the first two like a real answer would
    let numbers: Vec<String> = read.iter().flat_map(|r| r.lines()).filter_map(|l| l.strip_prefix('[').and_then(|x| x.split_once(']')).map(|(n, _)| n.to_string())).filter(|n| n.chars().all(|c| c.is_ascii_digit())).take(2).collect();
    if !numbers.is_empty() {
        out.push_str(&format!("这是开发版的**模拟回答**：搜到的记录里，最相关的是这几条{}。\n", numbers.iter().map(|n| format!("[{n}]")).collect::<String>()));
        return out;
    }
    out.push_str("这是开发版的**模拟回答**，下面是查到的内容的开头：\n");
    for r in read {
        let lines: Vec<&str> = r.lines().take(4).collect();
        out.push_str(&format!("\n> {}\n", lines.join("\n> ")));
    }
    out
}
