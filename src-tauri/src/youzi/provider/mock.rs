//! The mock backend: canned replies (dev builds, tests), no network.

use super::*;

pub const MOCK_REASONING: &str = "用户想检查排版。先列出要覆盖的格式：标题、列表、引用、表格、代码，\n再放几处不该生效的输入，比如原始 HTML。";

pub const MOCK_REPLY: &str = "## 排版自检\n\n这是开发版的**模拟回复**，用来检查消息的显示；正式版才会连接真正的模型。\n这一行紧跟在上一行后面。\n\n### 列表\n\n1. 第一项：包含 `行内代码`\n2. 第二项，下面还有子项：\n   - 子项 A\n   - 子项 B，带一个[链接](https://example.com)\n3. 第三项\n\n> 引用段落：阅读旧消息时，界面不会被拉到底部。\n\n| 模型 | 量化 | 上下文 |\n| --- | --- | --- |\n| Qwen3 14B | Q4_K_M | 16K |\n| Qwen3.5 9B | Q8_0 | 32K |\n\n```rust\nfn greet(name: &str) -> String {\n    format!(\"你好，{name}\")\n}\n```\n\n行内公式 $E = mc^2$，金额 $5 和 $10 不是公式。独立公式：\n\n$$\\int_0^1 x^2\\,dx = \\frac{1}{3}$$\n\n这些应该原样显示：<b>不是粗体</b>。\n\n最后一段。";

/// Mock: canned text; with tools it looks things up for some words of the question (data.rs
/// `mock_calls`), then answers from what came back (`mock_answer`).
pub(super) async fn mock_stream(thinking: bool, messages: &[Msg], opts: &Options, on: &mut (impl FnMut(Event) + Send)) -> Result<(), String> {
    let last_msg = messages.last();
    let last = last_msg.map_or("", |m| m.content.as_str());
    if last.contains("失败测试") {
        tokio::time::sleep(Duration::from_millis(300)).await;
        return Err("模拟的失败：模型回复意外中断。".into());
    }
    // Alibaba's content check turns down a model that thinks, not one that doesn't (Pub2MD's backup)
    if last.contains("审核测试") && thinking {
        return Err(failure::INSPECTED.into());
    }
    let system = messages.first().filter(|m| m.role == "system").map_or("", |m| m.content.as_str());
    #[cfg(test)]
    if [super::super::tidy::MARK, super::super::brief::MARK, super::super::yearly::MONTH_MARK, super::super::yearly::PIECE_MARK, super::super::assistants::translate::MARK, super::super::assistants::pub2md::prompts::READ].iter().any(|m| system.starts_with(*m)) {
        if last.contains("T3截断测试") {
            on(Event::Content(if system.starts_with(super::super::assistants::pub2md::prompts::READ) { r#"{"fixes":[]}"#.into() } else { "残缺正文".into() }));
            on(Event::Finished("length".into()));
            return Ok(());
        }
        if last.contains("T3内容过滤测试") {
            on(Event::Finished("content_filter".into()));
            return Ok(());
        }
        if last.contains("T3空回复测试") {
            on(Event::Content("  ".into()));
            on(Event::Finished("stop".into()));
            return Ok(());
        }
    }
    let flat: String = last.chars().filter(|c| !c.is_whitespace()).collect();
    let tools = !opts.tools.is_empty();
    // a tool said something is missing: ask (a fill-in); answered: the call again with it; loaded: call what was wanted
    if tools && !opts.no_calls && last_msg.is_some_and(|m| m.role == "tool") {
        let named: Vec<&str> = opts.tools.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
        let asked = messages.iter().rev().find(|m| m.role == "user").map_or("", |m| m.content.as_str());
        let calls = if named.contains(&super::super::ask::TOOL) && last.starts_with(super::super::tools::MISSING) {
            vec![super::super::ask::mock_fill(last)]
        } else if last.starts_with(super::super::ask::ANSWER_HEAD) {
            super::super::own::mock_after_answer(asked, last, &named).into_iter().map(|(name, args)| ToolCall { id: "mock-again".into(), name: name.into(), arguments: args.to_string() }).collect()
        } else if last.starts_with("已加载：") || last.starts_with("这个工具刚加载") {
            super::super::data::mock_calls(asked, system, &named)
        } else {
            vec![]
        };
        if !calls.is_empty() {
            tokio::time::sleep(Duration::from_millis(150)).await;
            on(Event::ToolCalls(calls));
            on(Event::Finished("tool_calls".into()));
            return Ok(());
        }
    }
    if tools && !opts.no_calls && last_msg.is_some_and(|m| m.role == "user") {
        let named: Vec<&str> = opts.tools.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
        let calls = if named.contains(&super::super::ask::TOOL) && last.contains("问我测试") {
            vec![super::super::ask::mock_call()]
        } else if named.contains(&super::super::assistants::janitor::agent::LOOK) {
            super::super::assistants::janitor::agent::mock_calls(last, system)
        } else {
            // Also look in pomelo_tools' directory so the mock loads on-demand tools first, then calls them.
            let dir: Vec<&str> = opts
                .tools
                .iter()
                .find(|t| t["function"]["name"] == super::super::tools::load::TOOL)
                .and_then(|t| t["function"]["description"].as_str())
                .map(|d| d.lines().skip(1).filter_map(|l| l.split_once('：').map(|(n, _)| n)).collect())
                .unwrap_or_default();
            let mut all = named.clone();
            all.extend(dir.iter().copied().filter(|n| !named.contains(n)));
            let wanted = super::super::data::mock_calls(last, system, &all);
            let mut to_load: Vec<String> = vec![];
            for c in &wanted {
                if !named.contains(&c.name.as_str()) && !to_load.contains(&c.name) {
                    to_load.push(c.name.clone());
                }
            }
            if !to_load.is_empty() && named.contains(&super::super::tools::load::TOOL) {
                vec![ToolCall { id: "mock-load".into(), name: super::super::tools::load::TOOL.into(), arguments: serde_json::json!({ "names": to_load }).to_string() }]
            } else {
                wanted.into_iter().filter(|c| named.contains(&c.name.as_str())).collect()
            }
        };
        if !calls.is_empty() {
            if thinking {
                on(Event::Reasoning("先查一下相关的数据。".into()));
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
            on(Event::ToolCalls(calls));
            on(Event::Finished("tool_calls".into()));
            return Ok(());
        }
    }
    let reply: String = if last.ends_with(super::super::delegate::BACK_RULE) {
        super::super::delegate::mock_back(last)
    } else if system.contains(super::super::delegate::WORKER_MARK) && last_msg.is_some_and(|m| m.role == "user") {
        super::super::delegate::mock_worker(last)
    } else if system.starts_with(super::super::assist::MARK) {
        super::super::assist::mock_reply(system, last)
    } else if system.starts_with(super::super::assistants::translate::MARK) {
        super::super::assistants::translate::mock_reply(system, last)
    } else if super::super::assistants::pub2md::prompts::is_mine(system) {
        super::super::assistants::pub2md::prompts::mock_reply(system, last)
    } else if tools && last_msg.is_some_and(|m| m.role == "tool") && last.starts_with(super::super::ask::ANSWER_HEAD) {
        super::super::ask::mock_reply(last)
    } else if tools && last_msg.is_some_and(|m| m.role == "tool") && system.contains(super::super::assistants::janitor::agent::MARK) {
        super::super::assistants::janitor::agent::mock_answer(messages)
    } else if tools && last_msg.is_some_and(|m| m.role == "tool") {
        super::super::data::mock_answer(messages)
    } else if let Some(page) = last.split("【我正在看的页面】\n").nth(1).filter(|_| last_msg.is_some_and(|m| m.role == "user")) {
        // a question from the 小窗: say what page came with it
        format!("这是开发版的**模拟回答**。我看到你正在看：\n\n> {}\n", page.trim().replace('\n', "\n> "))
    } else if system.ends_with(super::super::reading::EXTRACTION) {
        let piece = flat.split("】：").nth(1).unwrap_or("").chars().take(12).collect::<String>();
        format!("模拟要点：这一段约 {} 字，讲到「{piece}」。", last.chars().count())
    } else if system.ends_with(super::super::reading::COMPRESSION) {
        format!("模拟合并：{} 条要点合在一起。", last.matches("模拟").count().max(1))
    } else if last.contains("滚动测试") {
        (1..=60).map(|i| format!("第 {i} 段模拟回复：这里有一些用于检查长内容滚动的文字。\n\n")).collect()
    } else if last.contains(super::super::skills::SEARCHED_FIRST) {
        "这是开发版的**模拟回答**：网上搜到的里，最相关的是这几条[1][2]。".into()
    } else if system.starts_with(super::super::memory::TIDY_MARK) {
        super::super::memory::mock_tidy(last)
    } else if last.contains(super::super::memory::GREETING) {
        "你好呀，我是柚子。这是开发版的**模拟招呼**：我该怎么称呼你？最近在忙什么？想让我说话正式一点，还是随意些？".into()
    } else if system.starts_with(super::super::tidy::MARK) {
        super::super::tidy::mock_reply(system, last)
    } else if system.starts_with(super::super::atlas::MARK) {
        super::super::atlas::mock_reply(last)
    } else if system.starts_with(super::super::made::MARK) {
        super::super::made::mock_reply(last)
    } else if system.starts_with(super::super::brief::MARK) {
        "这是开发版的**模拟简报**：今天有几件待办要做，记得看看过期的那几件；有一份投递该跟进了。最近的笔记里常提到读书。\n心情：很忙".into()
    } else if system.starts_with(super::super::yearly::MONTH_MARK) {
        format!("模拟要点：这个月的记录约 {} 字。", last.chars().count())
    } else if system.starts_with(super::super::yearly::PIECE_MARK) {
        format!("模拟要点：这一段约 {} 字。", last.chars().count())
    } else if system.contains(super::super::yearly::YEAR_MARK) {
        let numbers: Vec<&str> = last.split("【这一年的数字】\n").nth(1).unwrap_or("").split("\n\n").next().unwrap_or("").lines().take(6).collect();
        let how = if last.contains("【每个月的要点】") { format!("读了 {} 个月的要点", last.matches("### ").count()) } else { "一次读完了全年的记录".into() };
        format!(
            "**这一年的关键词**：模拟 · 开发版 · 柚儿园\n\n这是开发版的**模拟年度总结**（{how}）。正式版会写成一封给你的信：一段总述、这一年的数字、按主题分块、你写下的话、这一年之最，最后是写给明年。\n\n## 这一年的数字\n\n{}\n\n## 写给明年\n\n明年也慢慢来。",
            numbers.join("\n")
        )
    } else if system.contains(super::super::schedule::NOTE_MARK) {
        "这是开发版的**模拟回答**：定时任务到点写好了。正式版会先查柚儿园的数据（只读），再写成这样一段。".into()
    } else if last.contains("【[1] ") {
        format!("{MOCK_REPLY}（参考了检索到的资料 [1]）")
    } else {
        MOCK_REPLY.into()
    };
    // Pub2MD's and 整理's long replies come at once (their own progress shows the chunks)
    let pub2md = super::super::assistants::pub2md::prompts::is_mine(system) || system.starts_with(super::super::tidy::MARK) || system.starts_with(super::super::memory::TIDY_MARK);
    let mut parts: Vec<(bool, &str)> = vec![];
    if thinking {
        parts.push((true, MOCK_REASONING));
    }
    parts.push((false, &reply));
    for (is_reasoning, text) in parts {
        let chars: Vec<char> = text.chars().collect();
        let (mut i, mut step) = (0, 0usize);
        while i < chars.len() {
            let n = (3 + step % 5).min(chars.len() - i);
            let piece: String = chars[i..i + n].iter().collect();
            on(if is_reasoning { Event::Reasoning(piece) } else { Event::Content(piece) });
            i += n;
            step += 1;
            if !pub2md {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
    let prompt: usize = messages.iter().map(|m| m.content.chars().count()).sum();
    on(Event::Finished("stop".into()));
    on(Event::Usage { prompt: prompt as i64, completion: reply.chars().count() as i64, cached: 0, written: 0 });
    Ok(())
}
