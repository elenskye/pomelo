//! 记忆本's 整理 (rules: memory.rs).

use super::*;

pub const TIDY_MARK: &str = "【整理记忆本】";

/// Its key in the prompts' list (prompts.rs) and the part I may change; the program adds `TIDY_MARK` and the JSON it reads.
pub const TIDY_KEY: &str = "tidy.memo";
pub const TIDY_PART: &str = "你在整理柚子的记忆本，里面是关于 Elen 的笔记，一条一件事
- 常驻的每次都带上，档案里的说到有关的事才找回来
- 常驻太多会挤，过时的会误导

## 要做的
- 说的是同一件事、能并成一件事的几条，用 merge 合并成一条
- 啰嗦的、写了主语的，用 edit 改写
  - 写了「最近」「下周」这类会过时的说法，也要改写
- 该退下来的常驻，用 archive 挪到档案
  - 事情已经结束：日期已过的安排、做完的事、换掉的说法
  - 标了「60 天没用到」
- 档案里又变得常用的，用 pin 挪回常驻，一般不用

## 规矩
- 不删任何一条，拿不准的不动
- 一条一件事，80 字以内，不写主语，写具体的数和日期
- 组只能用列出来的";
pub(super) const TIDY_FORMAT: &str = "只输出一个 JSON，没有别的字：{\"ops\": [{\"op\": \"merge\", \"ids\": [3, 8], \"content\": \"合并后的一条\"}, {\"op\": \"edit\", \"id\": 5, \"content\": \"改写后\"}, {\"op\": \"archive\", \"id\": 9}, {\"op\": \"pin\", \"id\": 12}]}
没什么要整理的就输出 {\"ops\": []}";

/// The 整理's instructions: `part` (mine or `TIDY_PART`) and the JSON it answers in.
pub fn tidy_prompt(part: &str) -> String {
    format!("{TIDY_MARK}{part}\n{TIDY_FORMAT}")
}

/// What needs a 整理 now: asked | full | None.
pub fn tidy_needed(conn: &Connection) -> Result<Option<&'static str>, String> {
    if store::pref_get::<bool>(conn, TIDY_PREF)?.unwrap_or(false) {
        return Ok(Some("asked"));
    }
    // full: once a day at most (a 整理 that kept them all waits)
    let last: Option<String> = conn.query_row("SELECT date(max(created_at), 'localtime') FROM memo_tidies", [], |r| r.get(0)).map_err(err)?;
    let today = today(conn)?;
    if last.is_some_and(|l| days_between(&l, &today) < 1) {
        return Ok(None);
    }
    if store::pref_get::<Failed>(conn, FAILED_PREF)?.is_some_and(|f| f.day == today && f.times >= TRIES) {
        return Ok(None);
    }
    Ok((pinned(conn)?.len() > PINNED_MAX).then_some("full"))
}

/// Failed 整理 in a row on one day: the pass runs every minute and each try is a paid call.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Failed { day: String, times: u32 }
const FAILED_PREF: &str = "memo.tidyFailed";
const TRIES: u32 = 3;

/// After a try: the error to show once it has given up (until I ask again, or tomorrow).
pub fn tidy_tried(conn: &Connection, result: &Result<(), String>) -> Result<Option<String>, String> {
    let day = today(conn)?;
    let before = store::pref_get::<Failed>(conn, FAILED_PREF)?.filter(|f| f.day == day && f.times < TRIES).map_or(0, |f| f.times);
    let times = if result.is_ok() { 0 } else { before + 1 };
    if times > 0 || before > 0 {
        store::pref_set(conn, FAILED_PREF, &Failed { day, times })?;
    }
    if times < TRIES {
        return Ok(None);
    }
    store::pref_set(conn, TIDY_PREF, &false)?;
    Ok(result.as_ref().err().cloned())
}

pub(super) fn days_between(from: &str, to: &str) -> i64 {
    match (from.get(..10), to.get(..10)) {
        (Some(a), Some(b)) => crate::modules::common::day_number(b) - crate::modules::common::day_number(a),
        _ => 0,
    }
}

/// Pinned memos 60 days old and unused for 60 days (only while 用到 is being recorded: something was used in that time).
pub fn stale(conn: &Connection, day: &str) -> Result<Vec<i64>, String> {
    let alive: Option<String> = conn.query_row("SELECT max(last_used) FROM memo_uses", [], |r| r.get(0)).map_err(err)?;
    if alive.is_none_or(|l| days_between(&l, day) >= STALE_DAYS) {
        return Ok(vec![]);
    }
    Ok(pinned(conn)?.into_iter().filter(|m| days_between(&m.created_at, day) >= STALE_DAYS && m.last_used.as_deref().is_none_or(|l| days_between(l, day) >= STALE_DAYS)).map(|m| m.id).collect())
}

/// The book as the 整理 model reads it.
pub fn tidy_material(conn: &Connection, day: &str) -> Result<String, String> {
    let old = stale(conn, day)?;
    let mut out = format!("今天是 {day}。组：{}\n", groups(conn)?.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join("、"));
    for (layer, title) in [("pinned", "常驻"), ("archive", "档案")] {
        out.push_str(&format!("\n## {title}\n"));
        for m in list(conn)?.into_iter().filter(|m| m.layer == layer) {
            let note = if old.contains(&m.id) { " · 60 天没用到" } else { "" };
            out.push_str(&format!("- [{}] {}｜{}｜记于 {}{note}\n", m.id, m.group, m.content, m.updated_at.get(..10).unwrap_or("")));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tidied {
    pub changes: Vec<String>,
    pub skipped: Vec<String>,
}

/// The model's ops applied one by one (a bad one is skipped), then the stale ones archived: one undoable step by the caller.
pub fn apply_tidy(conn: &Connection, reason: &str, reply: &str, day: &str) -> Result<Tidied, String> {
    let json = reply.find('{').and_then(|a| reply.rfind('}').map(|b| &reply[a..=b])).ok_or("整理结果没有 JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("整理的结果读不懂：{e}"))?;
    let ops = v["ops"].as_array().ok_or("整理结果缺少 ops 数组")?;
    let stale_now = stale(conn, day)?;
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT INTO memo_tidies (reason) VALUES (?1)", [reason]).map_err(err)?;
    let by = By { who: "tidy", message: None, tidy: Some(tx.last_insert_rowid()) };
    let mut out = Tidied::default();
    for op in ops {
        let kind = op["op"].as_str().unwrap_or("");
        let r = match kind {
            "merge" => merge(&tx, &ids_of(op), op["content"].as_str().unwrap_or(""), op["group"].as_str().and_then(|g| group_named(&tx, g).ok()), by).map(|m| format!("合并成：{}", m.content)),
            "edit" => match int(op, "id") {
                Some(id) => get(&tx, id).and_then(|b| edit(&tx, id, op["content"].as_str(), None, by).map(|m| format!("改写：{} → {}", b.content, m.content))),
                None => Err("没有编号".into()),
            },
            "archive" | "pin" => match int(op, "id") {
                Some(id) => set_layer(&tx, id, if kind == "pin" { "pinned" } else { "archive" }, by).map(|m| format!("{}：{}", if m.pinned() { "挪回常驻" } else { "挪到档案" }, m.content)),
                None => Err("没有编号".into()),
            },
            _ => Err(format!("不认识的操作「{kind}」")),
        };
        match r {
            Ok(c) => out.changes.push(c),
            Err(e) => out.skipped.push(format!("{op}：{e}")),
        }
    }
    if !ops.is_empty() && out.changes.is_empty() {
        return Err("整理结果没有可执行的操作".into());
    }
    for id in stale_now {
        match get(&tx, id) {
            Ok(m) if m.pinned() => {
                set_layer(&tx, id, "archive", by)?;
                out.changes.push(format!("挪到档案（60 天没用到）：{}", m.content));
            }
            _ => {}
        }
    }
    // still over PINNED_MAX (the model moved too little): the longest unused (用到, else last changed) go to the archive
    let mut left = pinned(&tx)?;
    if left.len() > PINNED_MAX {
        let when = |m: &Memo| m.last_used.clone().unwrap_or_else(|| m.updated_at.clone()).chars().take(10).collect::<String>();
        left.sort_by(|a, b| when(a).cmp(&when(b)).then(a.id.cmp(&b.id)));
        let over = left.len() - PINNED_MAX;
        for m in left.into_iter().take(over) {
            set_layer(&tx, m.id, "archive", by)?;
            out.changes.push(format!("挪到档案（常驻满了，最久没用到）：{}", m.content));
        }
    }
    tx.commit()?;
    Ok(out)
}

/// A 整理 gets its line in the main conversation: always when I asked; when the book was full only if something changed
/// (else it said 「没有要改的」 every day).
pub fn says(reason: &str, t: &Tidied) -> bool {
    reason == "asked" || !t.changes.is_empty()
}

/// The main conversation's line about a 整理.
pub fn tidy_line(t: &Tidied) -> String {
    if t.changes.is_empty() {
        return "整理了一遍记忆本，没有要改的。".into();
    }
    format!("整理了一遍记忆本，改了 {} 处：\n\n{}", t.changes.len(), t.changes.iter().map(|c| format!("- {c}")).collect::<Vec<_>>().join("\n"))
}

/// The mock model's 整理: the first two pinned memos of a group merged.
pub fn mock_tidy(material: &str) -> String {
    let mut by_group: Vec<(String, Vec<(i64, String)>)> = vec![];
    for l in material.split("## 档案").next().unwrap_or("").lines().filter_map(|l| l.strip_prefix("- [")) {
        let (id, rest) = l.split_once("] ").unwrap_or(("", ""));
        let parts: Vec<&str> = rest.split('｜').collect();
        if let (Ok(id), [g, c, ..]) = (id.parse::<i64>(), parts.as_slice()) {
            match by_group.iter_mut().find(|x| x.0 == *g) {
                Some(x) => x.1.push((id, c.to_string())),
                None => by_group.push((g.to_string(), vec![(id, c.to_string())])),
            }
        }
    }
    let ops: Vec<Value> = by_group
        .iter()
        .find(|x| x.1.len() >= 2)
        .map(|x| vec![json!({ "op": "merge", "ids": [x.1[0].0, x.1[1].0], "content": format!("{}；{}", x.1[0].1, x.1[1].1).chars().take(MAX_CHARS).collect::<String>() })])
        .unwrap_or_default();
    json!({ "ops": ops }).to_string()
}

/// 整理 when needed (tidy.rs's pass): the 整理 preset reads the book, Rust applies what it may, a line in the main conversation.
pub async fn tidy_pass(app: &AppHandle, target: &super::super::provider::Target, opts: super::super::provider::Options) -> Result<(), String> {
    let st = app.state::<AppState>();
    let Some(reason) = st.youzi.with_db(|c| tidy_needed(c))? else { return Ok(()) };
    let day = st.youzi.with_db(|c| today(c))?;
    let (material, part) = st.youzi.with_db(|c| Ok((tidy_material(c, &day)?, super::super::prompts::part(c, TIDY_KEY))))?;
    let (mut reply, mut finish) = (String::new(), String::new());
    super::super::provider::stream(target.clone(), vec![super::super::provider::Msg::new("system", &tidy_prompt(&part)), super::super::provider::Msg::new("user", &material)], opts, |e| {
        match e {
            super::super::provider::Event::Content(t) => reply.push_str(&t),
            super::super::provider::Event::Finished(r) => finish = r,
            _ => {}
        }
    })
    .await?;
    super::super::provider::check_finish(&finish)?;
    let t = st.with_youzi_undo("柚子：整理记忆本", |c| apply_tidy(c, reason, &reply, &day))?;
    st.youzi.with_db(|c| {
        store::pref_set(c, TIDY_PREF, &false)?;
        // after the reply being written, if one is (talk.rs `post`); a 整理 nobody asked for that changed nothing says nothing
        if !says(reason, &t) {
            return Ok(());
        }
        super::super::talk::post(c, None, "记忆本 · 整理", &tidy_line(&t), None, &|s| st.youzi.runs.busy_in(s))
    })?;
    if !t.skipped.is_empty() {
        eprintln!("[memo] 整理时跳过：{}", t.skipped.join("；"));
    }
    st.youzi.changed();
    Ok(())
}
