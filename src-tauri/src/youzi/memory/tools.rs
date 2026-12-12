//! 记忆本: 柚子's tools (自己做), each change its own undo step (rules: memory.rs).

use super::*;

/// How 柚子 writes memories (the main conversation's system message, after the persona).
pub const RULES: &str = "【记忆本】常驻的记忆见「记忆本 · 常驻」；档案里和这句话有关的会附在这句话后面（也能用 memory_find 找）。用记忆工具自己记、自己改，不用先问我；做了回复下面会冒一行，我能改、能撤。
- 记：以后还用得上的关于我的事：身体和健康、感情和家人、朋友同事是谁、工作上具体的公司和项目、偏好和口味、我们怎么相处、定下的事。
- 不记：收入、存款这类具体的数；一时的情绪和牢骚；柚儿园里查得到的（待办、账目、日子、书影……去查）；聊完就没用的小事。永远不记密码、证件号、卡号、验证码。
- 写法：一条只说一件事，80 字以内，不写主语（不写「用户」「我」「他」）；写具体的数和日期（今天是哪天见「今天是」），不写「最近」「下周」「今年」这类会过时的说法。
- 记过的有了变化（改口、有进展）：改写原来那条（memory_edit），写成现在的样子，不写「由 X 改成 Y」（旧说法自动留在这条的历史里），不另记一条；几条说的是同一件事就合并（memory_merge）；事情结束了、以后用不上了，挪到档案（memory_move）。
- 我说「记住…」或「/记住 …」：照这个写法记；我说「忘掉…」：删掉那条；我说「整理一下记忆」：用 memory_tidy。
- 组只能用已有的。";

/// While we're just getting to know each other (the book has nothing in it yet).
pub const FIRST_MEETING: &str = "【第一次见面】我们刚认识，记忆本还是空的。我说了怎么称呼、在忙什么、希望你怎么说话，就记下来；我不想答、说起别的，就顺着聊，别追问。";

/// The greeting's request (not saved as a question): 柚子 speaks first.
pub const GREETING: &str = "（这是我们第一次见面：主对话还是空的。你先开口，照你的人格打个招呼，自然地问我两三件事：怎么称呼我、最近在忙什么、希望你怎么跟我说话。简短，别写成问卷，也别调用工具。）";

pub fn definition(tool: &str, groups: &[String]) -> Option<Value> {
    let group = json!({ "type": "string", "enum": groups, "description": "放进哪个组（只能用已有的）" });
    let (description, props, required): (&str, Value, Vec<&str>) = match tool {
        ADD => ("记一条新的记忆（常驻）。一条一件事，80 字以内，不写主语，写具体的数和日期。和已有的某条说的是同一件事时别新记，改写那条。", json!({ "group": group, "content": { "type": "string", "description": "这一条，如「叫我小柚」「对芒果过敏」「2026-11-07 下午三点飞成都」" } }), vec!["group", "content"]),
        EDIT => ("改写一条记忆（改口、有进展），或换个组。写成现在的样子，不写原来是什么（旧说法会自动留在它的历史里）。", json!({ "id": { "type": "integer", "description": "记忆的编号" }, "content": { "type": "string", "description": "改成什么" }, "group": group }), vec!["id"]),
        MERGE => ("把说的是同一件事的几条合并成一条（留第一个编号）。", json!({ "ids": { "type": "array", "items": { "type": "integer" }, "description": "要合并的编号，两个以上" }, "content": { "type": "string", "description": "合并后的这一条" }, "group": group }), vec!["ids", "content"]),
        MOVE => ("把一条挪到档案（事情结束了、以后用不上了；说到相关的事时还能找回来），或从档案挪回常驻。", json!({ "id": { "type": "integer", "description": "记忆的编号" }, "layer": { "type": "string", "enum": ["archive", "pinned"], "description": "archive 档案，pinned 常驻" } }), vec!["id", "layer"]),
        DELETE => ("删掉一条记忆。只在我说忘掉、或它是记错了的时候用；过时的挪到档案。", json!({ "id": { "type": "integer", "description": "记忆的编号" } }), vec!["id"]),
        FIND => ("在档案里按意思找记忆（常驻的都在上面，不用找）。", json!({ "query": { "type": "string", "description": "找什么" } }), vec!["query"]),
        TIDY => ("现在整理记忆本：合并重复的、改写啰嗦的、把过时的挪到档案。在后台做，做完主对话里冒一行。我说「整理一下记忆」时用。", json!({}), vec![]),
        _ => return None,
    };
    Some(json!({ "type": "function", "function": { "name": tool, "description": description, "parameters": { "type": "object", "properties": props, "required": required } } }))
}

pub(super) fn done(label: String, text: String, m: &Memo) -> Answer {
    let rec = Rec { module: "youzi".into(), kind: "memo".into(), id: m.id, title: m.content.clone(), parent: None, day: None };
    Answer { module: Some("youzi".into()), label, state: super::super::own::DONE, text, records: vec![rec] }
}

pub(super) fn ids_of(a: &Value) -> Vec<i64> {
    a["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))).collect()).unwrap_or_default()
}

pub(super) fn int(a: &Value, k: &str) -> Option<i64> {
    a[k].as_i64().or_else(|| a[k].as_str().and_then(|s| s.trim().trim_matches(['[', ']']).parse().ok()))
}

pub(super) fn text(a: &Value, k: &str) -> Option<String> {
    a[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Runs a memory tool for the reply `message` (each change one undoable step).
pub async fn run_tool(app: &AppHandle, tool: &str, arguments: &str, message: i64) -> Answer {
    let a: Value = serde_json::from_str(arguments).unwrap_or_default();
    let st = app.state::<AppState>();
    let by = By::youzi(Some(message));
    let group = |c: &Connection| text(&a, "group").map(|g| group_named(c, &g)).transpose();
    match tool {
        ADD => {
            let content = text(&a, "content").unwrap_or_default();
            if let Err(e) = check(&content, true) {
                return Answer::failed("记忆 · 没记", format!("没记：{e}"));
            }
            if let Some(m) = too_like(app, &content).await {
                return Answer::failed("记忆 · 没记", format!("没记：和编号 {} 那条很像：「{}」。是同一件事就用 {EDIT} 改写那条（或 {MERGE}）。", m.id, m.content));
            }
            let made = st.with_youzi_undo("柚子：记下一条记忆", |c| {
                let g = group(c)?.ok_or("要写 group（放进哪个组）")?;
                let id = add(c, g, &content, "pinned", by)?;
                get(c, id)
            });
            match made {
                Ok(m) => {
                    tidy_if_full(app);
                    done(format!("记下了：{}", m.content), format!("已记下（编号 {}，{}）。回复下面有一行，我能改、能撤。", m.id, m.group), &m)
                }
                Err(e) => Answer::failed("记忆 · 没记", format!("没记：{e}")),
            }
        }
        EDIT => {
            let Some(id) = int(&a, "id") else { return Answer::failed("记忆 · 没改", "要写 id（记忆的编号）") };
            match st.with_youzi_undo("柚子：改写记忆", |c| {
                let g = group(c)?;
                let before = get(c, id)?;
                let after = edit(c, id, text(&a, "content").as_deref(), g, by)?;
                Ok((before, after))
            }) {
                Ok((b, m)) if b.content == m.content && b.group_id == m.group_id => Answer { module: None, label: "记忆 · 没变".into(), state: "ok", text: "和原来一样，没改。".into(), records: vec![] },
                Ok((_, m)) => done(format!("改了：{}", m.content), format!("已改（编号 {}）：{}。旧说法留在它的历史里。", m.id, m.content), &m),
                Err(e) => Answer::failed("记忆 · 没改", format!("没改：{e}")),
            }
        }
        MERGE => match st.with_youzi_undo("柚子：合并记忆", |c| {
            let g = group(c)?;
            merge(c, &ids_of(&a), &text(&a, "content").unwrap_or_default(), g, by)
        }) {
            Ok(m) => done(format!("合并成：{}", m.content), format!("已合并成编号 {}：{}。", m.id, m.content), &m),
            Err(e) => Answer::failed("记忆 · 没合并", format!("没合并：{e}")),
        },
        MOVE => {
            let Some(id) = int(&a, "id") else { return Answer::failed("记忆 · 没挪", "要写 id（记忆的编号）") };
            let layer = text(&a, "layer").unwrap_or_default();
            match st.with_youzi_undo(if layer == "pinned" { "柚子：记忆挪回常驻" } else { "柚子：记忆挪到档案" }, |c| set_layer(c, id, &layer, by)) {
                Ok(m) => done(format!("{}：{}", if m.pinned() { "挪回常驻" } else { "挪到档案" }, m.content), format!("编号 {} 已在{}。", m.id, if m.pinned() { "常驻" } else { "档案" }), &m),
                Err(e) => Answer::failed("记忆 · 没挪", format!("没挪：{e}")),
            }
        }
        DELETE => {
            let Some(id) = int(&a, "id") else { return Answer::failed("记忆 · 没删", "要写 id（记忆的编号）") };
            match st.with_youzi_undo("柚子：删掉记忆", |c| delete(c, id, by)) {
                Ok(m) => done(format!("忘掉了：{}", m.content), format!("已删掉编号 {}。⌘Z 能撤销。", m.id), &m),
                Err(e) => Answer::failed("记忆 · 没删", format!("没删：{e}")),
            }
        }
        FIND => {
            let q = text(&a, "query").unwrap_or_default();
            let found = match find_archive(app, &q, LIMIT).await {
                Ok(f) => f,
                Err(_) => {
                    // the vector service is off: by words
                    let n = norm(&q);
                    let grams: Vec<String> = n.chars().collect::<Vec<_>>().windows(2).map(|w| w.iter().collect()).collect();
                    st.youzi.with_db(|c| list(c)).unwrap_or_default().iter().filter(|m| !m.pinned() && grams.iter().any(|g| norm(&m.content).contains(g.as_str()))).take(LIMIT).map(used).collect()
                }
            };
            let body = if found.is_empty() { "档案里没找到。".to_string() } else { archive_block(&found) };
            Answer { module: None, label: format!("找档案（{} 条）", found.len()), state: "ok", text: body, records: vec![] }
        }
        TIDY => {
            let _ = st.youzi.with_db(|c| store::pref_set(c, TIDY_PREF, &true));
            let app = app.clone();
            tauri::async_runtime::spawn(async move { super::super::tidy::run(app).await });
            Answer { module: None, label: "开始整理记忆本".into(), state: "ok", text: "已经开始在后台整理，做完主对话里会冒一行。".into(), records: vec![] }
        }
        _ => Answer::failed("记忆", format!("不认识的工具：{tool}")),
    }
}

/// Over PINNED_MAX: a 整理 in the background.
pub(super) fn tidy_if_full(app: &AppHandle) {
    let full = app.state::<AppState>().youzi.with_db(|c| Ok(pinned(c)?.len() > PINNED_MAX)).unwrap_or(false);
    if full {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { super::super::tidy::run(app).await });
    }
}

/// The mock model's memory calls (only among `offered`): 「记住…」 / 「/记住 …」, 「忘掉…」, 「整理一下记忆」.
pub fn mock_calls(q: &str, system: &str, offered: &[&str]) -> Vec<(&'static str, Value)> {
    let q = q.trim();
    if offered.contains(&TIDY) && q.contains("整理一下记忆") {
        return vec![(TIDY, json!({}))];
    }
    if offered.contains(&DELETE) {
        if let Some(what) = q.strip_prefix("忘掉") {
            let what = what.trim().trim_end_matches(['。', '！', '!']);
            let id = system.lines().filter_map(|l| l.strip_prefix("- [")).find(|l| !what.is_empty() && l.contains(what)).and_then(|l| l.split(']').next()).and_then(|n| n.parse::<i64>().ok());
            if let Some(id) = id {
                return vec![(DELETE, json!({ "id": id }))];
            }
        }
    }
    if offered.contains(&ADD) {
        let rest = q.strip_prefix("/记住").or_else(|| q.strip_prefix("记住")).or_else(|| q.strip_prefix("叫我").map(|_| q));
        if let Some(r) = rest {
            let r = r.trim().trim_start_matches(['：', ':']).trim().trim_end_matches(['。', '！', '!']);
            if !r.is_empty() {
                let group = if r.starts_with("叫我") { "关于我" } else if r.contains("喜欢") || r.contains("不吃") { "偏好和口味" } else { "关于我" };
                return vec![(ADD, json!({ "group": group, "content": r }))];
            }
        }
    }
    vec![]
}
