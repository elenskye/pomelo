//! 开子对话: the main conversation proposes a 子对话 as an item of the reply's card (card.rs): its name, icon,
//! prompt and setup (library.rs `Setup`), maybe started from a template (named, or one called what the 子对话 is
//! called). Before confirming I can change all of it on the card (`edit`). Proposing and editing check it by making it
//! in a transaction rolled back; confirming makes it in one `with_youzi_undo` step (after the other items). 已撤销 = the
//! 子对话 is not there any more.

use super::Field;
use crate::modules::common::{err, norm, Tx};
use crate::youzi::data::Answer;
use crate::youzi::knowledge;
use crate::youzi::library::{self, Setup};
use crate::youzi::profiles;
use crate::youzi::skills::mine;
use crate::youzi::tools::SIDE_GROUPS;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const TOOL: &str = "pomelo_side_open";
pub const MODULE: &str = "side";
pub const KIND: &str = "side";
pub const LABEL: &str = "开子对话";

/// What confirming makes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub name: String,
    pub prompt: String,
    pub icon: Option<String>,
    pub setup: Setup,
}

pub fn definition() -> Value {
    let groups: Vec<&str> = SIDE_GROUPS.iter().map(|g| g.label()).collect();
    json!({ "type": "function", "function": {
        "name": TOOL,
        "description": "提议开一个子对话（放进确认卡片，我可以改了再开）：一个专门做一件事的对话，比如练口语、改简历。新开的什么都不带：要它像柚子一样说话、读写记忆本、用技能、查知识库，就写出来。可以从一个子对话模板开（template 写模板名），写了的参数盖过模板。",
        "parameters": { "type": "object", "properties": {
            "name": { "type": "string", "description": "子对话的名字，几个字" },
            "prompt": { "type": "string", "description": "它的提示词：扮演谁、做什么、怎么回答" },
            "template": { "type": "string", "description": "从哪个子对话模板开：模板名" },
            "persona": { "type": "boolean", "description": "带柚子的人格" },
            "memo_read": { "type": "boolean", "description": "读记忆本里常驻的" },
            "memo_write": { "type": "boolean", "description": "能往记忆本里记" },
            "tools": { "type": "array", "items": { "type": "string" }, "description": format!("能用的技能：{}；也能写我的技能的名字", groups.join("、")) },
            "libraries": { "type": "array", "items": { "type": "string" }, "description": "能查的知识库：库的名字（Inbox 本来就能查）" },
            "replace": { "type": "string", "description": super::REPLACE },
        }, "required": ["name"] },
    } })
}

fn flag(args: &Value, key: &str, now: bool) -> bool {
    args[key].as_bool().unwrap_or(now)
}

/// Checks a call and makes its item: the item, its title, the card's lines.
pub fn prepare(conn: &Connection, args: &Value) -> Result<(Item, String, Vec<Field>), String> {
    let name = args["name"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let template = match args["template"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => Some(library::template_named(conn, t)?.ok_or_else(|| {
            let all = library::templates(conn).unwrap_or_default();
            if all.is_empty() { format!("没有叫「{t}」的模板，也还没有别的模板：不写 template，自己写提示词") } else { format!("没有叫「{t}」的模板，现有：{}", all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join("、")) }
        })?),
        // called what a template is called, with nothing of its own: that template
        None if args["prompt"].as_str().is_none_or(|p| p.trim().is_empty()) => name.map(|n| library::template_named(conn, n)).transpose()?.flatten(),
        None => None,
    };
    let mut item = match &template {
        Some(t) => Item { name: t.name.clone(), prompt: t.prompt.clone(), icon: t.icon.clone(), setup: t.setup.clone() },
        None => Item::default(),
    };
    match name {
        Some(n) => item.name = n.to_string(),
        None if template.is_none() => return Err("缺：名字。先问我这个子对话叫什么".into()),
        None => {}
    }
    if let Some(p) = args["prompt"].as_str().map(str::trim).filter(|p| !p.is_empty()) {
        item.prompt = p.to_string();
    }
    let s = &mut item.setup;
    (s.persona, s.memo_read, s.memo_write) = (flag(args, "persona", s.persona), flag(args, "memo_read", s.memo_read), flag(args, "memo_write", s.memo_write));
    if let Some(list) = args["tools"].as_array() {
        let said: Vec<&str> = list.iter().filter_map(Value::as_str).map(str::trim).collect();
        let own = mine::list(conn)?;
        if let Some(bad) = said.iter().find(|w| !SIDE_GROUPS.iter().any(|g| g.label() == **w || g.key() == **w) && !own.iter().any(|m| m.name == **w)) {
            return Err(format!("没有「{bad}」这个技能，能用的：{}", SIDE_GROUPS.iter().map(|g| g.label()).chain(own.iter().map(|m| m.name.as_str())).collect::<Vec<_>>().join("、")));
        }
        s.tools = SIDE_GROUPS.iter().filter(|g| said.iter().any(|w| *w == g.label() || *w == g.key())).map(|g| g.key().to_string()).chain(own.iter().filter(|m| said.contains(&m.name.as_str())).map(mine::Mine::key)).collect();
    }
    if let Some(list) = args["libraries"].as_array() {
        let all = knowledge::libraries(conn)?;
        let mut ids = vec![];
        for n in list.iter().filter_map(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
            let l = all.iter().find(|l| l.name == n).or_else(|| all.iter().find(|l| norm(&l.name) == norm(n))).ok_or_else(|| format!("没有叫「{n}」的知识库，现有：{}", all.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("、")))?;
            if !l.inbox {
                ids.push(l.id);
            }
        }
        s.libraries = ids;
    }
    let (title, fields) = checked(conn, &mut item)?;
    Ok((item, title, fields))
}

/// Makes it in a transaction rolled back, and reads back what it got (names tidied, groups in order): title and lines.
fn checked(conn: &Connection, item: &mut Item) -> Result<(String, Vec<Field>), String> {
    let tx = Tx::begin(conn)?;
    let id = library::create_with(&tx, &item.name, &item.prompt, item.icon.as_deref(), &item.setup)?;
    let (name, icon): (String, Option<String>) = tx.query_row("SELECT title, icon FROM sessions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    let setup = library::setup(&tx, id)?;
    drop(tx);
    (item.name, item.icon, item.setup) = (name, icon, setup);
    let fields = fields(conn, item)?;
    Ok((item.name.clone(), fields))
}

/// The card's lines (and what the model is told): the prompt, then what it is set up with.
pub fn fields(conn: &Connection, item: &Item) -> Result<Vec<Field>, String> {
    let line = |label: &str, after: String, long: bool| Field { label: label.into(), before: None, after, long };
    let mut out = vec![];
    if !item.prompt.is_empty() {
        out.push(line("提示词", item.prompt.clone(), true));
    }
    let s = &item.setup;
    let on: Vec<&str> = [(s.persona, "柚子的人格"), (s.memo_read, "读记忆"), (s.memo_write, "写记忆")].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    if !on.is_empty() {
        out.push(line("开着", on.join("、"), false));
    }
    let ticked = s.ticked();
    let mut names: Vec<String> = ticked.groups.into_iter().map(|g| g.label().to_string()).collect();
    names.extend(mine::list(conn)?.into_iter().filter(|m| ticked.mine.contains(&m.id)).map(|m| m.name));
    if !names.is_empty() {
        out.push(line("技能", names.join("、"), false));
    }
    if !s.libraries.is_empty() {
        let all = knowledge::libraries(conn)?;
        out.push(line("知识库", s.libraries.iter().filter_map(|id| all.iter().find(|l| l.id == *id)).map(|l| l.name.as_str()).collect::<Vec<_>>().join("、"), false));
    }
    if let Some(p) = s.profile.as_deref().and_then(profiles::id_of) {
        if let Some(p) = profiles::get(conn, p)? {
            out.push(line("预设", p.name, false));
        }
    }
    Ok(out)
}

/// Adds the item to the reply's card; its 1-based number.
pub fn add(conn: &Connection, run_id: i64, item: &Item, title: &str, fields: &[Field]) -> Result<usize, String> {
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT OR IGNORE INTO cards (run_id) VALUES (?1)", [run_id]).map_err(err)?;
    let n: i64 = tx.query_row("SELECT count(*) FROM card_items WHERE run_id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    tx.execute(
        "INSERT INTO card_items (run_id, position, tool, module, title, fields, input) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![run_id, n, TOOL, MODULE, title, serde_json::to_string(fields).map_err(err)?, serde_json::to_string(item).map_err(err)?],
    )
    .map_err(err)?;
    tx.commit()?;
    Ok(n as usize + 1)
}

/// Puts a checked item in place of a pending card's item (the model's `replace`, or my change on the card).
pub fn replace(conn: &Connection, run_id: i64, position: i64, item: &Item, title: &str, fields: &[Field]) -> Result<(), String> {
    let n = conn
        .execute(
            "UPDATE card_items SET tool = ?3, module = ?4, title = ?5, fields = ?6, input = ?7, options = NULL, chosen = NULL WHERE run_id = ?1 AND position = ?2 AND (SELECT state FROM cards WHERE run_id = ?1) = 'pending'",
            params![run_id, position, TOOL, MODULE, title, serde_json::to_string(fields).map_err(err)?, serde_json::to_string(item).map_err(err)?],
        )
        .map_err(err)?;
    if n == 0 { Err("那一条已经不能改了".into()) } else { Ok(()) }
}

/// My change on the card before confirming: checked as proposing is.
pub fn edit(conn: &Connection, run_id: i64, position: i64, mut item: Item) -> Result<(), String> {
    let tool: Option<String> = conn.query_row("SELECT tool FROM card_items WHERE run_id = ?1 AND position = ?2", params![run_id, position], |r| r.get(0)).optional().map_err(err)?;
    // a pending item kept under its old name too (tools/mod.rs `LEGACY`)
    if tool.as_deref().map(crate::youzi::tools::current) != Some(TOOL) {
        return Err("卡片里没有这一条".into());
    }
    let (title, fields) = checked(conn, &mut item)?;
    replace(conn, run_id, position, &item, &title, &fields)
}

/// What the model is told.
pub fn answer(result: Result<(usize, String, Vec<Field>), String>, run_id: i64, replaced: bool) -> Answer {
    match result {
        Ok((n, title, fields)) => Answer {
            module: None,
            label: format!("{LABEL} · {title}"),
            state: "ok",
            text: format!(
                "已{}确认卡片（第 {n} 条，编号 {}），等用户确认：{LABEL} · {title}（{}）。告诉用户已经放进卡片、可以在卡片上改了再开，不要说已经开好。",
                if replaced { "换掉" } else { "放进" },
                super::card::reference(run_id, n as i64 - 1),
                fields.iter().map(super::card::field_text).collect::<Vec<_>>().join("；")
            ),
            records: vec![],
        },
        Err(e) if e.starts_with("缺：") => Answer { module: None, label: format!("{LABEL} · 缺信息"), state: "missing", text: e, records: vec![] },
        Err(e) => Answer::failed(format!("{LABEL} · 没提议"), format!("没有提议：{e}")),
    }
}

/// Confirming one item (inside the card's undoable step): the new 子对话's id.
pub fn apply(conn: &Connection, item: &Item) -> Result<i64, String> {
    library::create_with(conn, &item.name, &item.prompt, item.icon.as_deref(), &item.setup)
}

/// The 子对话 is not there any more (⌘Z, deleted).
pub fn gone(conn: &Connection, session: i64) -> bool {
    conn.query_row("SELECT 1 FROM sessions WHERE id = ?1 AND kind = 'side'", [session], |_| Ok(())).optional().ok().flatten().is_none()
}

/// The mock model: 「开个雅思口语考官」「开一个叫…的子对话」.
pub fn mock_call(q: &str) -> Option<Value> {
    let q = q.trim().trim_end_matches(['。', '！', '!', '吧']);
    let rest = ["帮我开个", "帮我开一个", "开个", "开一个"].iter().find_map(|p| q.strip_prefix(p))?;
    let name = rest.trim().trim_start_matches('叫').trim_end_matches("子对话").trim_end_matches('的').trim().trim_matches(['「', '」']);
    if name.is_empty() || name.chars().count() > 20 {
        return None;
    }
    Some(json!({ "name": name, "prompt": format!("你是{name}。照这个身份和我对话，一次只说一段。") }))
}
