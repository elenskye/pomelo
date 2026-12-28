//! 记忆本: 柚子's tools (自己做), each change its own undo step (rules: memory.rs).

use super::*;

/// How 柚子 writes memories (the main conversation's system message, after the persona).
pub const RULES: &str = "【记忆本】用 pomelo_memory 自己记、自己改，不用先问 Elen，做了回复下面会冒一行，Elen 能改、能撤
- 常驻的记忆见「记忆本 · 常驻」
- 档案里和这句话有关的会附在这句话后面，也能用 find 找

## 记什么
- 以后还用得上的、关于 Elen 的事
  - 身体和健康、感情和家人、朋友同事是谁
  - 工作上具体的公司和项目、偏好和口味
  - 你们怎么相处、定下的事
- 这些不记
  - 收入、存款这类具体的数
  - 一时的情绪和牢骚
  - 柚儿园里查得到的，比如待办、账目、日子、书影，要用时去查
  - 聊完就没用的小事
- 永远不记密码、证件号、卡号、验证码

## 怎么写
- 一条只说一件事，80 字以内
- 不写主语，「Elen」「用户」「我」都不写
- 写具体的数和日期，今天是哪天见「今天是」
  - 「最近」「下周」「今年」这类说法会过时，换成日期
- 组只能用已有的

## 有变化时
- 记过的事改口了、有进展了，用 edit 改写原来那条，不另记
  - 直接写成现在的样子，不写「由 X 改成 Y」，旧说法会自动留在历史里
- 几条说的是同一件事，用 merge 合并，留第一个编号
- 事情结束了、以后用不上了，用 move 挪到档案

## Elen 说起记忆时
- 说「记住…」，照上面的写法记
- 说「忘掉…」「删掉…」或者记错了，用 delete 删掉，说了删就不改成挪档案
- 没说删、只是过时的，挪到档案
- 说「整理一下记忆」，用 tidy
  - 它在后台合并重复的、改写啰嗦的、把过时的挪到档案，做完主对话里冒一行";

/// While we're just getting to know each other (the book has nothing in it yet).
pub const FIRST_MEETING: &str = "【第一次见面】你和 Elen 刚认识，记忆本还是空的
- Elen 说了怎么称呼、在忙什么、希望你怎么说话，就记下来
- Elen 不想答、说起别的，就顺着聊，不追问";

/// The greeting's request when the 记忆本 is empty too (not saved as a question): 柚子 speaks first.
pub const GREETING: &str = "（这是你和 Elen 第一次见面，主对话还是空的，你先开口
- 照你的人格打个招呼
- 自然地问两三件事：怎么称呼、最近在忙什么、希望你怎么说话
- 简短，像聊天，不写成问卷，也不调用工具）";

/// The same when it isn't (the main conversation was cleared): we know each other.
pub const HELLO: &str = "（主对话刚清空，Elen 打开了它，你先开口
- 你们早就认识，记忆本里有 Elen 的事，不再问怎么称呼、在忙什么
- 照你的人格，像老朋友那样打个招呼，一两句话
- 可以顺口接一件记得的事，不知道现在怎样了就问一句，不当成已经知道
- 不把记得的事一条条列出来，也不调用工具）";

pub fn is_greeting(question: &str) -> bool {
    question == GREETING || question == HELLO
}

/// The tool, with the groups that may be filed into.
pub fn definition(groups: &[String]) -> Value {
    let id = json!({ "type": "integer", "description": "edit / move / delete：记忆的编号" });
    json!({ "type": "function", "function": { "name": TOOL, "description": "读写记忆本\n- add 新记，edit 改写，merge 合并\n- move 挪层，delete 删\n- find 搜档案，tidy 后台整理", "parameters": { "type": "object", "properties": {
        "action": { "type": "string", "enum": ACTIONS },
        "group": { "type": "string", "enum": groups, "description": "add / edit / merge：记忆组" },
        "content": { "type": "string", "description": "add / edit / merge：记忆正文" },
        "id": id,
        "ids": { "type": "array", "items": { "type": "integer" }, "description": "merge：要合并的编号，两个以上" },
        "layer": { "type": "string", "enum": ["archive", "pinned"], "description": "move：archive 档案，pinned 常驻" },
        "query": { "type": "string", "description": "find：要找的事，用自然的说法" }
    }, "required": ["action"] } } })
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

/// Runs pomelo_memory for the reply `message` by its `action` (each change one undoable step): what needs the vector
/// service or the window (add's likeness check, find, tidy) here, the rest in `apply`.
pub async fn run_tool(app: &AppHandle, arguments: &str, message: i64) -> Answer {
    let a: Value = serde_json::from_str(arguments).unwrap_or_default();
    let st = app.state::<AppState>();
    match a["action"].as_str().map(str::trim).unwrap_or("") {
        ADD => {
            let content = text(&a, "content").unwrap_or_default();
            if let Err(e) = check(&content, true) {
                return Answer::failed("记忆 · 没记", format!("没记：{e}"));
            }
            if let Some(m) = too_like(app, &content).await {
                return Answer::failed("记忆 · 没记", format!("没记：和编号 {} 那条很像：「{}」。是同一件事就用 action={EDIT} 改写那条（或 {MERGE}）。", m.id, m.content));
            }
            let done = apply(&st, &a, message);
            if done.state == super::super::own::DONE {
                tidy_if_full(app);
            }
            done
        }
        FIND => {
            let q = text(&a, "query").unwrap_or_default();
            let found = match find_archive(app, &q, LIMIT).await {
                Ok(f) => f,
                Err(_) => by_words(&st, &q),
            };
            found_answer(&found)
        }
        TIDY => {
            let a = tidy_asked(&st);
            let app = app.clone();
            tauri::async_runtime::spawn(async move { super::super::tidy::run(app).await });
            a
        }
        _ => apply(&st, &a, message),
    }
}

/// tidy: asked for (a preference, not undone); run_tool starts the pass.
pub fn tidy_asked(st: &AppState) -> Answer {
    let _ = st.youzi.with_db(|c| store::pref_set(c, TIDY_PREF, &true));
    Answer { module: None, label: "开始整理记忆本".into(), state: "ok", text: "已经开始在后台整理，做完主对话里会冒一行。".into(), records: vec![] }
}

/// The archive memos sharing two characters with `q` (the vector service is off).
pub fn by_words(st: &AppState, q: &str) -> Vec<UsedMemory> {
    let n = norm(q);
    let grams: Vec<String> = n.chars().collect::<Vec<_>>().windows(2).map(|w| w.iter().collect()).collect();
    st.youzi.with_db(|c| list(c)).unwrap_or_default().iter().filter(|m| !m.pinned() && grams.iter().any(|g| norm(&m.content).contains(g.as_str()))).take(LIMIT).map(used).collect()
}

pub fn found_answer(found: &[UsedMemory]) -> Answer {
    let body = if found.is_empty() { "档案里没找到。".to_string() } else { archive_block(found) };
    Answer { module: None, label: format!("找档案（{} 条）", found.len()), state: "ok", text: body, records: vec![] }
}

/// pomelo_memory's actions that change the book (add after its likeness check, edit, merge, move, delete), each one
/// undoable step; any other action is told which there are.
pub fn apply(st: &AppState, a: &Value, message: i64) -> Answer {
    let by = By::youzi(Some(message));
    let group = |c: &Connection| text(a, "group").map(|g| group_named(c, &g)).transpose();
    match a["action"].as_str().map(str::trim).unwrap_or("") {
        ADD => {
            let content = text(a, "content").unwrap_or_default();
            if let Err(e) = check(&content, true) {
                return Answer::failed("记忆 · 没记", format!("没记：{e}"));
            }
            let made = st.with_youzi_undo("柚子：记下一条记忆", |c| {
                let g = group(c)?.ok_or("要写 group（放进哪个组）")?;
                let id = add(c, g, &content, "pinned", by)?;
                get(c, id)
            });
            match made {
                Ok(m) => done(format!("记下了：{}", m.content), format!("已记下（编号 {}，{}）\n- 回复下面有一行，Elen 能改、能撤", m.id, m.group), &m),
                Err(e) => Answer::failed("记忆 · 没记", format!("没记：{e}")),
            }
        }
        EDIT => {
            let Some(id) = int(a, "id") else { return Answer::failed("记忆 · 没改", "要写 id（记忆的编号）") };
            match st.with_youzi_undo("柚子：改写记忆", |c| {
                let g = group(c)?;
                let before = get(c, id)?;
                let after = edit(c, id, text(a, "content").as_deref(), g, by)?;
                Ok((before, after))
            }) {
                Ok((b, m)) if b.content == m.content && b.group_id == m.group_id => Answer { module: None, label: "记忆 · 没变".into(), state: "ok", text: "和原来一样，没改。".into(), records: vec![] },
                Ok((_, m)) => done(format!("改了：{}", m.content), format!("已改（编号 {}）：{}。旧说法留在它的历史里。", m.id, m.content), &m),
                Err(e) => Answer::failed("记忆 · 没改", format!("没改：{e}")),
            }
        }
        MERGE => match st.with_youzi_undo("柚子：合并记忆", |c| {
            let g = group(c)?;
            merge(c, &ids_of(a), &text(a, "content").unwrap_or_default(), g, by)
        }) {
            Ok(m) => done(format!("合并成：{}", m.content), format!("已合并成编号 {}：{}。", m.id, m.content), &m),
            Err(e) => Answer::failed("记忆 · 没合并", format!("没合并：{e}")),
        },
        MOVE => {
            let Some(id) = int(a, "id") else { return Answer::failed("记忆 · 没挪", "要写 id（记忆的编号）") };
            let layer = text(a, "layer").unwrap_or_default();
            match st.with_youzi_undo(if layer == "pinned" { "柚子：记忆挪回常驻" } else { "柚子：记忆挪到档案" }, |c| set_layer(c, id, &layer, by)) {
                Ok(m) => done(format!("{}：{}", if m.pinned() { "挪回常驻" } else { "挪到档案" }, m.content), format!("编号 {} 已在{}。", m.id, if m.pinned() { "常驻" } else { "档案" }), &m),
                Err(e) => Answer::failed("记忆 · 没挪", format!("没挪：{e}")),
            }
        }
        DELETE => {
            let Some(id) = int(a, "id") else { return Answer::failed("记忆 · 没删", "要写 id（记忆的编号）") };
            match st.with_youzi_undo("柚子：删掉记忆", |c| delete(c, id, by)) {
                Ok(m) => done(format!("忘掉了：{}", m.content), format!("已删掉编号 {}。⌘Z 能撤销。", m.id), &m),
                Err(e) => Answer::failed("记忆 · 没删", format!("没删：{e}")),
            }
        }
        other => Answer::failed("记忆 · 没做", format!("action 写 {}（「{other}」不是）", ACTIONS.join(" / "))),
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

/// The mock model's memory calls (when pomelo_memory is `offered`): 「记住…」, 「忘掉…」, 「整理一下记忆」.
pub fn mock_calls(q: &str, system: &str, offered: &[&str]) -> Vec<(&'static str, Value)> {
    let q = q.trim();
    if !offered.contains(&TOOL) {
        return vec![];
    }
    if q.contains("整理一下记忆") {
        return vec![(TOOL, json!({ "action": TIDY }))];
    }
    {
        if let Some(what) = q.strip_prefix("忘掉") {
            let what = what.trim().trim_end_matches(['。', '！', '!']);
            let id = system.lines().filter_map(|l| l.strip_prefix("- [")).find(|l| !what.is_empty() && l.contains(what)).and_then(|l| l.split(']').next()).and_then(|n| n.parse::<i64>().ok());
            if let Some(id) = id {
                return vec![(TOOL, json!({ "action": DELETE, "id": id }))];
            }
        }
    }
    {
        let rest = q.strip_prefix("记住").or_else(|| q.strip_prefix("叫我").map(|_| q));
        if let Some(r) = rest {
            let r = r.trim().trim_start_matches(['：', ':']).trim().trim_end_matches(['。', '！', '!']);
            if !r.is_empty() {
                let group = if r.starts_with("叫我") { "关于我" } else if r.contains("喜欢") || r.contains("不吃") { "偏好和口味" } else { "关于我" };
                return vec![(TOOL, json!({ "action": ADD, "group": group, "content": r }))];
            }
        }
    }
    vec![]
}
