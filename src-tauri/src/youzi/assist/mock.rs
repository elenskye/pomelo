//! 面板帮手's mock model (dev builds, tests; mockIpc.ts mirrors it).

use super::*;

/// What the mock model answers to an assist prompt.
pub fn mock_reply(system: &str, user: &str) -> String {
    let first_kind = |s: &str| s.split("里选：").nth(1).or_else(|| s.split("里选一个：").nth(1)).and_then(|r| r.split(['、', '；', '"']).next()).unwrap_or("").to_string();
    if system.contains("拆成各个字段") || system.contains("要改的字段") {
        return mock_quick(system, user);
    }
    if system.contains("英文标题和英文摘要") {
        let title = user.lines().next().and_then(|l| l.strip_prefix("标题：")).unwrap_or("");
        format!("{{\"title\": \"[Mock] {title}\", \"summary\": \"A mock summary of this piece.\"}}")
    } else if system.contains("润色") {
        let text = user.split("原文：\n").nth(1).unwrap_or(user);
        format!("{}（模拟润色）", text.replace('很', "非常"))
    } else if system.contains("补全信息") {
        format!("{{\"creator\": \"模拟作者\", \"country\": \"美国\", \"kind\": \"{}\"}}", first_kind(system))
    } else if system.contains("招聘信息") {
        "```json\n{\"company\": \"模拟公司\", \"position\": \"产品经理\", \"location\": \"上海\"}\n```".into()
    } else if system.contains("子任务") {
        "[\"列出要做的步骤\", \"先做第一步\", \"检查一遍\"]".into()
    } else if system.contains("转成待办") {
        mock_note_tasks(user)
    } else if system.contains("出门") {
        let k = first_kind(system);
        format!("[{{\"name\": \"充电宝\", \"kind\": \"{k}\"}}, {{\"name\": \"雨伞\", \"kind\": \"{k}\"}}, {{\"name\": \"常用药\", \"kind\": \"{k}\"}}]")
    } else if system.contains("接着往下写") {
        "接着写下去的一段。（模拟续写）".into()
    } else {
        "（模拟）".into()
    }
}

/// The mock model's 一句话填好 / 改好: a few plain rules (a number is the amount, 下周X a date, what follows
/// 「：」 the 内容 / 备注, a word starting http the link, 每天 a daily rule…); 改好 writes only what it finds.
pub(super) fn mock_quick(system: &str, sentence: &str) -> String {
    let editing = system.contains("要改的字段");
    let after = |key: &str| system.split(key).nth(1).map(|r| r.split(['、', '；', '（', '"']).next().unwrap_or("").to_string()).unwrap_or_default();
    let next_week = |day: &str| system.split(&format!("下周{day} ")).nth(1).map(|r| r.chars().take(10).collect::<String>());
    let date = ["一", "二", "三", "四", "五", "六", "日"].iter().find(|d| sentence.contains(&format!("下周{d}"))).and_then(|d| next_week(d));
    let number: String = sentence.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let url = sentence.split_whitespace().find(|w| w.starts_with("http")).map(String::from);
    let without_url = url.as_ref().map_or(sentence.to_string(), |u| sentence.replace(u.as_str(), "")).trim().to_string();
    let (head, note) = match without_url.split_once('：') {
        Some((h, n)) if !n.trim().is_empty() => (h.trim().to_string(), Some(n.trim().to_string())),
        _ => (without_url.clone(), None),
    };
    let mut v = serde_json::Map::new();
    let mut put = |k: &str, x: Value| {
        v.insert(k.into(), x);
    };
    if let Some(n) = &note {
        put("note", n.as_str().into());
    }
    if let Some(u) = &url {
        put("link", u.as_str().into());
    }
    if editing && (sentence.contains("不要链接") || sentence.contains("删掉链接")) {
        put("clear", serde_json::json!(["link"]));
    }
    if system.contains("支出分类") {
        if let Ok(n) = number.parse::<f64>() {
            put("amount", n.into());
        }
        if !editing {
            put("flow", "out".into());
            put("kind", after("支出分类之一：").into());
            put("note", sentence.split(|c: char| c.is_ascii_digit() || c.is_whitespace()).next().unwrap_or("").into());
        }
        if sentence.contains("退款") {
            put("refund", true.into());
        }
        for (word, code) in [("日元", "JPY"), ("日币", "JPY"), ("円", "JPY"), ("JPY", "JPY"), ("yen", "JPY"), ("新币", "SGD"), ("港币", "HKD"), ("美元", "USD"), ("人民币", "CNY")] {
            if sentence.contains(word) {
                put("currency", code.into());
            }
        }
    } else if system.contains("截止日期") {
        if !editing {
            put("title", head.trim_start_matches(|c: char| "下周一二三四五六日前每天".contains(c)).trim().into());
            put("group", after("分组之一：").into());
        }
        if let Some(d) = date {
            put("due_date", d.into());
        }
        if sentence.contains("每天") {
            put("type", if sentence.contains("打卡") { "打卡" } else { "重复" }.into());
            put("rule", "daily".into());
        }
    } else if system.contains("渠道之一") {
        if !editing {
            let rest = head.split("投了").nth(1).unwrap_or(&head);
            let mut parts = rest.split(['，', ',']);
            let first = parts.next().unwrap_or("");
            let (company, position) = first.split_once('的').unwrap_or((first, ""));
            put("company", company.trim().into());
            put("position", position.trim().into());
            put("location", parts.next().unwrap_or("").trim().into());
            put("channel", parts.next().unwrap_or("").trim().into());
            put("status", after("状态之一：").into());
        }
    } else if system.contains("出发日期") {
        if !editing {
            put("name", head.trim_start_matches(|c: char| "下周一二三四五六日去".contains(c)).trim().into());
            put("template", after("模板之一：").into());
        }
        if let Some(d) = date {
            put("depart_on", d.into());
        }
    } else {
        if !editing {
            let title = head.split(['，', ',']).next().unwrap_or(&head).trim_start_matches("看完了").trim_start_matches("读完了").trim();
            put("title", title.into());
        }
        if sentence.contains('完') {
            put("status", "done".into());
        }
        for (word, n) in [("五星", 5), ("四星", 4), ("三星", 3), ("两星", 2), ("一星", 1)] {
            if sentence.contains(word) {
                put("rating", n.into());
            }
        }
    }
    Value::Object(v).to_string()
}

/// The mock model's 柚子转为待办: a card per line of the note (its list items or sentences), up to 5; what
/// follows 「：」 is its 内容, 每天 a daily check-in.
pub(super) fn mock_note_tasks(user: &str) -> String {
    let note = user.split_once("：\n").map_or(user, |(_, n)| n).split("\n\n已经转成的待办").next().unwrap_or("");
    let cards: Vec<Value> = note
        .split(['\n', '；', '。'])
        .map(|l| l.trim().trim_start_matches(|c: char| c == '-' || c.is_ascii_digit() || c == '.').trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(5)
        .map(|l| {
            let (title, body) = l.split_once('：').map_or((l.as_str(), None), |(t, b)| (t, Some(b.trim())));
            let mut card = serde_json::json!({ "title": title.trim() });
            if let Some(b) = body.filter(|b| !b.is_empty()) {
                card["note"] = b.into();
            }
            if l.contains("每天") {
                card["type"] = "打卡".into();
                card["rule"] = "daily".into();
            }
            card
        })
        .collect();
    Value::Array(cards).to_string()
}
