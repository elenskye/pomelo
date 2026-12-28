//! 来日方长: a day, new or changed (gifts, ideas).

use super::*;
use crate::modules::days as day;

pub const TOOL: &str = "pomelo_write_day";

pub fn definition(access: &Access) -> Option<Value> {
    if !access.offered().iter().any(|m| m.key == day::KEY) { return None }
    let gift = json!({"type":"object","properties":{"year":{"type":"string"},"gift":{"type":"string"}},"required":["year","gift"],"additionalProperties":false});
    Some(json!({"type":"function","function":{"name":TOOL,"description":"提议记或改日子\n- 生日可追加礼物和点子\n- 证件只记名称和到期日","parameters":{"type":"object","required":["action"],"properties":{
        "action":{"type":"string","enum":["add","edit"]}, "id":{"type":"integer"}, "find":{"type":"string","description":"原名称"},
        "kind":{"type":"string","enum":["day","birthday","document"]}, "name":{"type":"string"}, "date":{"type":"string","description":"生日可用 --MM-DD"},
        "repeat":{"type":"string","enum":["none","year","month","week"]}, "remind":{"type":"array","items":{"type":"integer"},"description":"提前几天"},
        "pinned":{"type":"boolean"}, "note":{"type":"string"}, "ideas":{"type":"string"}, "gifts":{"type":"array","items":gift},
        "add_idea":{"type":"string","description":"追加点子"}, "add_gift":gift, "replace":{"type":"string","description":REPLACE}
    }}}}))
}

pub fn plan(c: &Connection, a: &Value, _question: &str, today: &str) -> Result<make::Plan, String> {
    let mut patch = a.clone();
    patch.as_object_mut().unwrap().retain(|k,v| !v.is_null() && !matches!(k.as_str(),"action"|"find"|"id"|"replace"));
    for (add, full) in [("add_idea","ideas"),("add_gift","gifts")] {
        if !a[add].is_null() && !a[full].is_null() { return Err(format!("{add} 和 {full} 只写一个")) }
    }
    let ids = match a["action"].as_str() {
        Some("add") => vec![None],
        Some("edit") => {
            let found = make::select(day::list(c, today)?, |d| d.id, |d| d.name.clone(), a, "find")?;
            found.into_iter().map(|d| Some(d.id)).collect()
        }
        _ => return Err("action 请写 add 或 edit".into()),
    };
    Ok(make::some(ids.into_iter().map(|id| Op::Day { id, patch: patch.clone() }).collect()))
}

pub fn apply(c: &Connection, op: &Op, today: &str) -> Result<ops::Written, String> {
    let Op::Day { id, patch } = op else { unreachable!() };
    let mut p = patch.clone();
    let old = id.map(|id| day::get(c, today, id)).transpose()?;
    // Append against the current row so another item on the card isn't overwritten.
    if let Some(v) = p.as_object_mut().unwrap().remove("add_idea") {
        let idea = v.as_str().filter(|s| !s.trim().is_empty()).ok_or("add_idea 请写一条点子")?;
        p["ideas"] = json!(match old.as_ref().and_then(|d| d.ideas.as_ref()) {
            Some(s) => format!("{s}\n{idea}"),
            None => idea.into(),
        });
    }
    if let Some(v) = p.as_object_mut().unwrap().remove("add_gift") {
        let mut gifts = old.iter().flat_map(|d| &d.gifts).map(|g| json!(g)).collect::<Vec<_>>();
        gifts.push(v);
        p["gifts"] = json!(gifts);
    }
    let patch: day::DayPatch = ops::patch(&p)?;
    let d = match id {
        Some(id) => day::update(c, *id, patch, today)?,
        None => day::create(c, patch, today)?,
    };
    if d.kind != day::Kind::Birthday && (!p["ideas"].is_null() || !p["gifts"].is_null()) { return Err("只有 birthday 能写礼物和点子".into()) }
    if !p["repeat"].is_null() && p["repeat"] != d.repeat.as_str() { return Err("生日每年重复，证件不重复，请去掉 repeat".into()) }
    Ok(ops::rec(day::KEY, "day", d.id, None, Some(d.date)))
}
