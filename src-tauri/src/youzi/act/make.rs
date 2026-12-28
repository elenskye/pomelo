//! A write tool's arguments → what to propose (`Op`s). Read with read.rs: names
//! matched to existing 分类 / 分组 / 状态 / 模板, dates worked out by Rust. An edit names its record
//! with words (`fit`): one fits → it; several → up to `MAX` for the user to pick (newest / best
//! first); none → an error telling the model to ask.

use super::ops::{Op, Rewrite};
use super::read::{currency_code, date, date_in, pick, text};
use super::*;
use crate::modules::common::{add_days, err, norm};
use crate::modules::{articles, books, drawing, films, finance, jobs, kinds, notes, packing, todo};
use rusqlite::Connection;
use serde_json::{json, Value};

/// Candidates listed for the user to pick from.
pub const MAX: usize = 5;

/// What one call proposes: one op, or several candidates; `extra`: lines the record's own don't
/// show (an edited trip's new and packed items), per op; `note`: told to the model.
#[derive(Debug, Default)]
pub struct Plan {
    pub ops: Vec<(Op, Vec<Field>)>,
    /// Candidates beyond the listed ones.
    pub more: usize,
    pub note: Option<String>,
}

fn one(op: Op) -> Result<Plan, String> {
    Ok(Plan { ops: vec![(op, vec![])], ..Default::default() })
}

pub(super) fn some(ops: Vec<Op>) -> Plan {
    let more = ops.len().saturating_sub(MAX);
    Plan { ops: ops.into_iter().take(MAX).map(|o| (o, vec![])).collect(), more, note: None }
}

/// A module's 类型 (分类, 渠道…) by name, for `pick`.
fn kind_names(c: &Connection, module: &str) -> Result<Vec<(i64, String)>, String> {
    Ok(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)).collect())
}

/// Yuan (a number or 「¥35」) → cents.
pub(super) fn cents(a: &Value, k: &str) -> Option<i64> {
    let v = a.get(k)?;
    let y = v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_start_matches(['¥', '$']).replace(',', "").parse().ok()))?;
    (y.is_finite() && y.abs() < 1e10).then(|| (y * 100.0).round() as i64)
}

fn list(a: &Value, k: &str) -> Vec<String> {
    match a.get(k) {
        Some(Value::Array(v)) => v.iter().filter_map(Value::as_str).map(|s| s.trim().chars().take(100).collect::<String>()).filter(|s| !s.is_empty()).collect(),
        Some(Value::String(s)) => s.split(['、', '，', ',']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}

/// The dates the model gave for `keys`; when the question names one date and the model gave exactly
/// one of them, that one is Rust's reading of it (small models get 「下周五」 wrong) — unless the model
/// gave today: in 「午饭 35，昨天打车 20」 the 午饭 is today's (tried on the real model).
fn dates(a: &Value, keys: &[&str], question: &str, today: &str) -> Vec<Option<String>> {
    let mut v: Vec<Option<String>> = keys.iter().map(|k| date(a, k)).collect();
    let given: Vec<usize> = keys.iter().enumerate().filter(|(_, k)| a.get(**k).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())).map(|(i, _)| i).collect();
    if let (Some(d), [i]) = (date_in(question, today), given.as_slice()) {
        if v[*i].as_deref() != Some(today) {
            v[*i] = Some(d);
        }
    }
    v
}

/// The items `query` means: whole-name matches if any; else those containing every word; else those
/// sharing most of its character pairs (best first). Otherwise in the given order.
pub fn fit<T>(items: Vec<T>, name: impl Fn(&T) -> String, query: &str) -> Vec<T> {
    let q = norm(query);
    if q.is_empty() {
        return vec![];
    }
    let named: Vec<(T, String)> = items.into_iter().map(|t| { let n = norm(&name(&t)); (t, n) }).collect();
    if named.iter().any(|(_, n)| *n == q) {
        return named.into_iter().filter(|(_, n)| *n == q).map(|(t, _)| t).collect();
    }
    let words: Vec<String> = query.split(|c: char| c.is_whitespace() || "，,、;；".contains(c)).map(norm).filter(|w| !w.is_empty()).collect();
    let all = |n: &str| words.iter().all(|w| n.contains(w.as_str()));
    if named.iter().any(|(_, n)| all(n)) {
        return named.into_iter().filter(|(_, n)| all(n)).map(|(t, _)| t).collect();
    }
    let chars: Vec<char> = q.chars().collect();
    let pairs: Vec<String> = chars.windows(2).map(|w| w.iter().collect()).collect();
    if pairs.is_empty() {
        return vec![];
    }
    let mut scored: Vec<(f32, usize, T)> = named
        .into_iter()
        .enumerate()
        .map(|(i, (t, n))| (pairs.iter().filter(|p| n.contains(p.as_str())).count() as f32 / pairs.len() as f32, i, t))
        .filter(|(s, _, _)| *s >= 0.6)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, t)| t).collect()
}

pub(super) fn select<T>(items: Vec<T>, id: impl Fn(&T) -> i64, name: impl Fn(&T) -> String, a: &Value, key: &str) -> Result<Vec<T>, String> {
    let found = if let Some(n) = a["id"].as_i64() {
        if !a[key].is_null() { return Err(format!("id 和 {key} 只填一个")) }
        items.into_iter().filter(|i| id(i) == n).collect()
    } else {
        fit(items, name, a[key].as_str().ok_or_else(|| format!("请写 id 或 {key}"))?)
    };
    if found.is_empty() { return Err(format!("没找到，请核对 id 或 {key}")) }
    Ok(found)
}

pub fn plan(c: &Connection, tool: &str, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    if matches!(tool, ADD_ENTRY | EDIT_ENTRY | ADD_JOB | EDIT_JOB | FINISH_LESSON | ADD_TRIP | EDIT_TRIP | ADD_NOTE | EDIT_NOTE | ADD_ARTICLE | EDIT_ARTICLE | days::TOOL | made::TOOL) {
        for (k,v) in a.as_object().unwrap() {
            if v.is_null() { continue }
            match k.as_str() {
                "find" | "job" | "trip" | "lesson" | "course" | "note" | "new_note" | "old" | "new" | "content" | "append" | "after" | "name" | "title" | "company" | "position" | "location" | "channel" | "kind" | "status" if !v.is_string() => return Err(format!("{k} 请写文字")),
                "id" if tool == EDIT_ARTICLE && v.is_string() => (),
                "refund_of" if tool == ADD_ENTRY && v.is_string() => (),
                "id" | "refund_of" if v.as_i64().is_none() => return Err(format!("{k} 请写数字编号")),
                "pinned" | "archived" | "restore" | "stopped" | "undo" | "follow_up" if !v.is_boolean() => return Err(format!("{k} 请写 true 或 false")),
                "status" if matches!(tool, FINISH_LESSON | made::TOOL) && !matches!(v.as_str(),Some("done"|"doing"|"todo")) => return Err("status 请写 done、doing 或 todo".into()),
                "amount" | "was" if cents(a,k).is_none_or(|n| n <= 0) => return Err(format!("{k} 请写正数金额")),
                "add" | "pack" | "unpack" | "remove" if !v.is_string() && !v.as_array().is_some_and(|xs| xs.iter().all(|x| x.as_str().is_some_and(|x| !x.trim().is_empty()))) => return Err(format!("{k} 请写物品名数组")),
                _ => (),
            }
        }
    }
    if matches!(tool, EDIT_NOTE | EDIT_ARTICLE) && !a["old"].is_null() && !a["new"].is_string() {
        return Err("old 请配合 new，删掉这段用空串".into());
    }
    if matches!(tool, ADD_ENTRY | EDIT_ENTRY) {
        let fixed = match a["object"].as_str() {
            None if a["object"].is_null() => false,
            Some("entry") => false,
            Some("fixed") => true,
            _ => return Err("object 请写 entry 或 fixed".into()),
        };
        let invalid: &[&str] = if fixed { &["on","was","day","end_day","refund_of"] } else { &["name","rule","next_day","stopped"] };
        if let Some(k) = invalid.iter().find(|k| !a[**k].is_null()) { return Err(format!("{k} 不适用于这个 object，请核对 entry 或 fixed")) }
        if !a["refund_of"].is_null() && !a["kind"].is_null() { return Err("退款跟随原支出分类，请去掉 kind".into()) }
        if !a["currency"].is_null() && a["currency"].as_str().and_then(currency_code).is_none() { return Err("currency 请写 CNY/SGD/HKD/USD/JPY".into()) }
        if !a["flow"].is_null() && !matches!(a["flow"].as_str(),Some("in"|"out"|"收入"|"支出")) { return Err("flow 请写 in 或 out".into()) }
    }
    match tool {
        ADD_ENTRY => add_entry(c, a, question, today),
        EDIT_ENTRY => edit_entry(c, a, question, today),
        SET_BALANCE => set_balance(c, a, question, today),
        ADD_TASK => add_task(c, a, question, today),
        EDIT_TASK => edit_task(c, a, question, today),
        ADD_JOB => add_job(c, a, question, today),
        EDIT_JOB => edit_job(c, a, question, today),
        ADD_WORK => add_work(c, a, today),
        EDIT_WORK => edit_work(c, a),
        FINISH_LESSON => finish_lesson(c, a),
        ADD_TRIP => add_trip(c, a, question, today),
        EDIT_TRIP => edit_trip(c, a, question, today),
        ADD_NOTE => add_note(a),
        EDIT_NOTE => edit_note(c, a),
        ADD_ARTICLE => add_article(a),
        EDIT_ARTICLE => edit_article(c, a),
        bookmarks::TOOL => bookmarks::plan(c, a, question, today),
        days::TOOL => days::plan(c, a, question, today),
        made::TOOL => made::plan(c, a, question, today),
        delete::TOOL => delete::plan(c, a, question, today),
        _ => Err("没有这个工具".into()),
    }
}

// ---------- 钱来钱往 ----------

fn add_entry(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let amount = cents(a, "amount").filter(|n| *n > 0).ok_or("没说金额")?;
    let kind = text(a, "kind", 20);
    let (out_kind, in_kind) = (pick(kind.clone(), &kind_names(c, finance::OUT_KINDS)?), pick(kind, &kind_names(c, finance::IN_KINDS)?));
    // said, else what its 分类 is, else a 支出
    let income = match text(a, "flow", 10).as_deref() {
        Some("in" | "收入") => true,
        Some("out" | "支出") => false,
        _ => in_kind.is_some() && out_kind.is_none(),
    };
    // none said: the one used most lately; none lately: like the 收支 panel, the first open account's, else CNY
    let usual = || c.query_row("SELECT currency FROM fin_entries WHERE day >= date(?1, '-60 days') GROUP BY currency ORDER BY count(*) DESC LIMIT 1", [today], |r| r.get::<_, String>(0)).ok();
    let currency = match text(a, "currency", 10).and_then(|s| currency_code(&s).map(String::from)).or_else(usual) {
        Some(c) => c,
        None => finance::accounts(c)?.into_iter().find(|x| !x.closed).map_or("CNY".into(), |x| serde_json::to_value(x.currency).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or("CNY".into())),
    };
    let mut patch = json!({ "flow": if income { "in" } else { "out" }, "amount": amount, "currency": currency });
    if !a["kind"].is_null() && a["kind"] != "未分类" && (if income { in_kind } else { out_kind }).is_none() {
        return Err("请用该收支方向已有的分类 kind".into());
    }
    if let Some(k) = if income { in_kind } else { out_kind } {
        patch["kindId"] = json!(k);
    }
    if let Some(n) = text(a, "note", 1000) {
        patch["note"] = json!(n);
    }
    if a["object"] == "fixed" {
        for (k,dest) in [("name","name"),("rule","rule"),("next_day","nextDay"),("stopped","stopped")] {
            if !a[k].is_null() { patch[dest] = a[k].clone(); }
        }
        return one(Op::Fixed { id: None, patch });
    }
    let d = dates(a,&["day","end_day"],question,today);
    if !a["day"].is_null() && d[0].is_none() { return Err("day 请写 YYYY-MM-DD".into()) }
    patch["day"] = json!(d[0].as_deref().unwrap_or(today));
    if !a["end_day"].is_null() { patch["endDay"] = json!(d[1].as_ref().ok_or("end_day 请写 YYYY-MM-DD")?); }
    if !a["refund_of"].is_null() {
        let originals = if let Some(id) = a["refund_of"].as_i64() {
            vec![finance::entry(c,id)?]
        } else {
            let q = a["refund_of"].as_str().filter(|s| !s.trim().is_empty()).ok_or("refund_of 请写原支出编号或备注")?;
            let entries = finance::entries_between(c,"1900-01-01",patch["day"].as_str().unwrap_or(today))?;
            fit(entries.into_iter().filter(|e| e.flow == finance::Flow::Out && !e.is_refund).collect(), |e| e.note.clone().unwrap_or_default(),q)
        };
        if originals.is_empty() { return Err("没找到原支出，请核对 refund_of".into()) }
        patch["isRefund"] = json!(true);
        return Ok(some(originals.into_iter().map(|e| {
            let mut patch = patch.clone();
            patch["refundOf"] = json!(e.id);
            if a["currency"].is_null() { patch["currency"] = json!(e.currency); }
            Op::AddEntry { patch }
        }).collect()));
    }
    one(Op::AddEntry { patch })
}

fn edit_entry(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let fixed = a["object"] == "fixed";
    let d = dates(a, &["on", "day", "end_day"], question, today);
    if !a["day"].is_null() && d[1].is_none() { return Err("day 请写 YYYY-MM-DD".into()) }
    if !a["end_day"].is_null() && d[2].is_none() { return Err("end_day 请写 YYYY-MM-DD".into()) }
    let (on, day) = (d[0].clone(), d[1].clone());
    if text(a, "on", 20).is_some() && on.is_none() {
        return Err("原日期 on 不正确，请用 YYYY-MM-DD".into());
    }
    let (find, was, amount, kind) = (text(a, "find", 50), cents(a, "was"), cents(a, "amount").filter(|n| *n > 0), text(a, "kind", 20));
    let note = a["note"].as_str();
    let flow = text(a, "flow", 10).map(|f| match f.as_str() {
        "in" | "收入" => Ok(finance::Flow::In),
        "out" | "支出" => Ok(finance::Flow::Out),
        _ => Err("收支方向 flow 要用 in 或 out"),
    }).transpose()?;
    let currency = text(a, "currency", 10).map(|s| currency_code(&s).ok_or("币种 currency 不正确，请选 CNY/SGD/HKD/USD/JPY")).transpose()?;
    if !fixed && a["end_day"].is_null() && a["refund_of"].is_null() && amount.is_none() && kind.is_none() && day.is_none() && note.is_none() && flow.is_none() && currency.is_none() {
        return Err("没说要改成什么（金额、分类、日期、备注、方向或币种）".into());
    }
    if a["id"].is_null() && find.is_none() && was.is_none() && on.is_none() {
        return Err("没说是哪一笔：请问 Elen（哪天的、备注是什么、多少钱）".into());
    }
    let (outs, ins) = (kind_names(c, finance::OUT_KINDS)?, kind_names(c, finance::IN_KINDS)?);
    let from = on.clone().unwrap_or_else(|| add_days(today, -30));
    let to = on.as_deref().unwrap_or(today);
    let mut st = c.prepare("SELECT id, flow, kind_id, note, day FROM fin_entries WHERE day BETWEEN ?1 AND ?2 AND (?3 IS NULL OR amount = ?3) ORDER BY day DESC, id DESC").map_err(err)?;
    let mut search = |from: &str, to: &str| -> Result<Vec<(i64, finance::Flow, Option<i64>, Option<String>, String)>, String> {
        let mut rows = st.query_map(rusqlite::params![from, to, was], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, finance::Flow>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?))).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
        if find.as_deref() == Some("未分类") {
            rows.retain(|e| e.2.is_none());
        } else if let Some(f) = &find {
            rows = fit(rows, |e| {
                let names = if e.1 == finance::Flow::In { &ins } else { &outs };
                format!("{} {}", e.3.as_deref().unwrap_or(""), e.2.and_then(|k| names.iter().find(|x| x.0 == k)).map_or("", |x| x.1.as_str()))
            }, f);
        }
        rows.sort_by(|a, b| b.4.cmp(&a.4).then(b.0.cmp(&a.0)));
        Ok(rows)
    };
    let mut found = if fixed {
        select(finance::fixed_list(c)?, |f| f.id, |f| f.name.clone(), a, "find")?.into_iter().map(|f| (f.id,f.flow,f.kind_id,f.note,f.next_day)).collect()
    } else if let Some(id) = a["id"].as_i64() {
        if find.is_some() || was.is_some() || on.is_some() { return Err("已写 id，请去掉 find、was、on".into()) }
        let e = finance::entry(c,id)?;
        vec![(id,e.flow,e.kind_id,e.note,e.day)]
    } else { search(&from, to)? };
    if found.is_empty() && on.is_none() {
        found = search("0001-01-01", &add_days(&from, -1))?;
    }
    if found.is_empty() {
        let what = [on.map(|d| d.replace('-', "/")), find, was.map(|w| format!("{} 元", w as f64 / 100.0))].into_iter().flatten().collect::<Vec<_>>().join("、");
        return Err(format!("没找到「{what}」这笔收支：请问 Elen 是哪一笔"));
    }
    let mut ops = vec![];
    for (id, old_flow, old_kind, _, _) in found {
        let mut patch = json!({});
        if let Some(n) = amount {
            patch["amount"] = json!(n);
        }
        let next_flow = flow.unwrap_or(old_flow);
        let names = if next_flow == finance::Flow::In { &ins } else { &outs };
        if kind.as_deref() == Some("未分类") {
            patch["kindId"] = Value::Null;
        } else if let Some(k) = &kind {
            let id = pick(Some(k.clone()), names).ok_or_else(|| format!("没有适用于该收支方向的「{k}」分类，请指定正确的分类 kind"))?;
            patch["kindId"] = json!(id);
        } else if next_flow != old_flow && old_kind.is_some_and(|id| !names.iter().any(|x| x.0 == id)) {
            return Err("原分类不适用于新的收支方向，请同时指定新分类 kind".into());
        }
        if let Some(f) = flow {
            patch["flow"] = json!(f);
        }
        if let Some(c) = &currency {
            patch["currency"] = json!(c);
        }
        if let Some(n) = note {
            patch["note"] = json!(n);
        }
        if let Some(d) = &day {
            patch["day"] = json!(d);
        }
        if fixed {
            for (k,dest) in [("name","name"),("rule","rule"),("next_day","nextDay"),("stopped","stopped")] {
                if !a[k].is_null() { patch[dest] = a[k].clone(); }
            }
            ops.push(Op::Fixed { id: Some(id), patch });
        } else {
            if let Some(end) = &d[2] { patch["endDay"] = json!(end); }
            if let Some(original) = a["refund_of"].as_i64() {
                patch["isRefund"] = json!(true);
                patch["refundOf"] = json!(original);
            }
            ops.push(Op::EditEntry { id, patch });
        }
    }
    Ok(some(ops))
}

fn set_balance(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let name = text(a, "account", 50).ok_or("没说是哪个账户")?;
    let amount = cents(a, "amount").ok_or("没说余额是多少")?;
    let day = dates(a, &["day"], question, today).remove(0).unwrap_or_else(|| today.to_string());
    let open: Vec<finance::Account> = finance::accounts(c)?.into_iter().filter(|x| !x.closed).collect();
    let all = joined(open.iter().map(|x| x.name.clone()).collect());
    let found = fit(open, |x| x.name.clone(), &name);
    if found.is_empty() {
        return Err(format!("没有叫「{name}」的账户（只找未关闭的，有：{all}）：请问 Elen 是哪个"));
    }
    Ok(some(found.into_iter().map(|x| Op::SetBalance { account: x.id, day: day.clone(), amount }).collect()))
}

// ---------- 一步一步 ----------

/// Tasks by completion, recently touched first: (id, title).
fn tasks(c: &Connection, done: bool) -> Result<Vec<(i64, String)>, String> {
    let mut st = c.prepare("SELECT id, title FROM todo_tasks WHERE done = ?1 ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st.query_map([done], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// [start, due] like the panel: one day said is the day it's due; a start only before an end.
fn span(d: Vec<Option<String>>) -> (Option<String>, Option<String>) {
    match (d[0].clone(), d[1].clone()) {
        (Some(s), None) => (None, Some(s)),
        (s, d) => (s.filter(|s| d.as_ref().is_some_and(|d| s < d)), d),
    }
}

fn add_task(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let title = text(a, "title", 200).ok_or("没说任务是什么")?;
    let (start, due) = span(dates(a, &["start_date", "due_date"], question, today));
    let mut base = json!({ "title": title });
    if let Some(d) = start {
        base["startDate"] = json!(d);
    }
    if let Some(d) = due {
        base["dueDate"] = json!(d);
    }
    if let Some(n) = text(a, "note", 2000) {
        base["note"] = json!(n);
    }
    if let Some(p) = text(a, "parent", 100) {
        let parents = fit(tasks(c, false)?, |t| t.1.clone(), &p);
        if parents.is_empty() {
            return Err(format!("没找到叫「{p}」的任务（只找没完成的）：请问 Elen 要加在哪个任务下面"));
        }
        return Ok(some(parents.into_iter().map(|(id, _)| { let mut patch = base.clone(); patch["parentId"] = json!(id); Op::AddTask { patch } }).collect()));
    }
    // the 分组 / 目标 the model picked from the list (it knows where similar tasks are; the card
    // shows it), else the first 分组
    let goals: Vec<todo::Goal> = todo::goals(c)?.into_iter().filter(|g| g.status == todo::GoalStatus::Active).collect();
    let goal = pick(text(a, "goal", 60), &goals.iter().map(|g| (g.id, g.name.clone())).collect::<Vec<_>>());
    let groups: Vec<(i64, String)> = todo::groups(c)?.into_iter().map(|g| (g.id, g.name)).collect();
    let group = match goal.and_then(|id| goals.iter().find(|g| g.id == id)).map(|g| g.group_id) {
        Some(g) => g,
        None => pick(text(a, "group", 60), &groups).or(groups.first().map(|g| g.0)).ok_or("还没有分组，先在一步一步里建一个")?,
    };
    base["groupId"] = json!(group);
    if let Some(g) = goal {
        base["goalId"] = json!(g);
    }
    one(Op::AddTask { patch: base })
}

fn edit_task(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let name = text(a, "task", 100).ok_or("没说是哪个任务")?;
    let done = a.get("done").and_then(Value::as_bool).unwrap_or(false);
    let amount = a.get("amount").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64))).filter(|n| (1..=100_000).contains(n));
    let (start, due) = span(dates(a, &["start_date", "due_date"], question, today));
    let mut patch = json!({});
    if let Some(t) = text(a, "title", 200) {
        patch["title"] = json!(t);
    }
    if let Some(n) = text(a, "note", 2000) {
        patch["note"] = json!(n);
    }
    if let Some(d) = start {
        patch["startDate"] = json!(d);
    }
    if let Some(d) = due {
        patch["dueDate"] = json!(d);
    }
    if let Some(g) = text(a, "goal", 60) {
        let goals: Vec<todo::Goal> = todo::goals(c)?.into_iter().filter(|x| x.status == todo::GoalStatus::Active).collect();
        let id = pick(Some(g.clone()), &goals.iter().map(|x| (x.id, x.name.clone())).collect::<Vec<_>>()).ok_or(format!("没有叫「{g}」的进行中的目标"))?;
        patch["groupId"] = json!(goals.iter().find(|x| x.id == id).map(|x| x.group_id));
        patch["goalId"] = json!(id);
    } else if let Some(g) = text(a, "group", 60) {
        let groups: Vec<(i64, String)> = todo::groups(c)?.into_iter().map(|x| (x.id, x.name)).collect();
        let id = pick(Some(g.clone()), &groups).ok_or(format!("没有叫「{g}」的分组（有：{}）", joined(groups.iter().map(|x| x.1.clone()).collect())))?;
        patch["groupId"] = json!(id);
        patch["goalId"] = Value::Null;
    }
    let edits = patch.as_object().is_some_and(|o| !o.is_empty());
    if !done && amount.is_none() && !edits {
        return Err("没说要做什么（完成、打卡、记进度、改标题、说明、日期或分组）".into());
    }
    let mut found = fit(tasks(c, false)?, |t| t.1.clone(), &name);
    if found.is_empty() && !done && amount.is_none() {
        found = fit(tasks(c, true)?, |t| t.1.clone(), &name);
    }
    if found.is_empty() {
        return Err(format!("没找到叫「{name}」的{}任务：请问 Elen 是哪一个", if done || amount.is_some() { "未完成" } else { "" }));
    }
    Ok(some(found.into_iter().map(|(id, _)| Op::EditTask { id, patch: edits.then(|| patch.clone()), done: done && amount.is_none(), log: amount }).collect()))
}

// ---------- 投石问路 ----------

fn add_job(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let sts: Vec<jobs::Status> = jobs::statuses(c)?.into_iter().filter(|x| x.stage != jobs::Stage::Wish).collect();
    // a step that names no status: 「投了」 is the first one, anything else is asked again (not dropped);
    // none given but the question says 投了: the first one too
    let said = text(a, "status", 20).or_else(|| ["投了", "投递了", "已投", "刚投"].iter().any(|w| question.contains(w)).then(|| "投了".to_string()));
    let status = match (pick(text(a, "status", 20), &sts.iter().map(|x| (x.id, x.name.clone())).collect::<Vec<_>>()), said) {
        (Some(id), _) => Some(id),
        (None, Some(s)) => Some(match sts.iter().find(|x| s.contains('投') && x.stage == jobs::Stage::Applied) {
            Some(x) => x.id,
            None => return Err(format!("没有「{s}」这个状态（有：{}）", joined(sts.iter().map(|x| x.name.clone()).collect()))),
        }),
        (None, None) => None,
    };
    let mut patch = json!({ "company": text(a, "company", 100).unwrap_or_default() });
    for (k, max) in [("position", 100), ("location", 50), ("note", 5000)] {
        if let Some(v) = text(a, k, max) {
            patch[k] = json!(v);
        }
    }
    if !a["link"].is_null() { patch["link"] = a["link"].clone(); }
    if !a["channel"].is_null() { patch["kindId"] = json!(pick(text(a,"channel",20),&kind_names(c,jobs::CHANNELS)?).ok_or("channel 请写已有渠道")?); }
    if status.is_none() && !a["day"].is_null() { return Err("day 请和 status 一起写".into()) }
    if let Some(s) = status {
        let day = dates(a, &["day"], question, today).remove(0).or_else(|| a["day"].is_null().then(|| today.to_string())).ok_or("day 请写 YYYY-MM-DD")?;
        let mut steps: Vec<jobs::Step> = jobs::statuses(c)?
            .into_iter()
            .filter(|x| !matches!(x.stage, jobs::Stage::Wish | jobs::Stage::Closed))
            .map(|x| jobs::Step { status_id: x.id, done: false, done_on: None })
            .collect();
        match steps.iter_mut().find(|x| x.status_id == s) {
            Some(x) => (x.done, x.done_on) = (true, Some(day)),
            None => steps.push(jobs::Step { status_id: s, done: true, done_on: Some(day) }),
        }
        patch["steps"] = serde_json::to_value(steps).map_err(err)?;
    }
    one(Op::AddJob { patch })
}

fn edit_job(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let undo = a["undo"] == true;
    let follow_up = a["follow_up"] == true;
    if undo && (a["status"].is_null() || !a["day"].is_null()) { return Err("撤掉步骤请写 status，去掉 day".into()) }
    let (status, note) = (text(a, "status", 20), text(a, "note", 2000));
    let new_note = a["new_note"].as_str();
    if note.is_some() && new_note.is_some() {
        return Err("note 是追加备注，new_note 是替换备注，请只传一个".into());
    }
    let mut base = json!({});
    for (k, max) in [("company", 100), ("position", 100), ("location", 50)] {
        if let Some(v) = text(a, k, max) {
            base[k] = json!(v);
        }
    }
    if !a["link"].is_null() { base["link"] = a["link"].clone(); }
    if let Some(channel) = text(a, "channel", 20) {
        let id = pick(Some(channel.clone()), &kind_names(c, jobs::CHANNELS)?).ok_or_else(|| format!("没有叫「{channel}」的渠道"))?;
        base["kindId"] = json!(id);
    }
    if let Some(n) = new_note {
        base["note"] = json!(n);
    }
    if status.is_none() && text(a, "day", 10).is_some() {
        return Err("改状态日期时请同时指定状态 status".into());
    }
    if !follow_up && status.is_none() && note.is_none() && base.as_object().is_some_and(|o| o.is_empty()) {
        return Err("没说要改什么（公司、岗位、城市、渠道、状态或备注）".into());
    }
    let sts: Vec<(i64, String)> = jobs::statuses(c)?.into_iter().filter(|x| x.stage != jobs::Stage::Wish).map(|x| (x.id, x.name)).collect();
    let step = match &status {
        Some(s) => Some(pick(Some(s.clone()), &sts).ok_or(format!("没有「{s}」这个状态（有：{}）", joined(sts.iter().map(|x| x.1.clone()).collect())))?),
        None => None,
    };
    let day = dates(a, &["day"], question, today).remove(0).or_else(|| a["day"].is_null().then(|| today.to_string())).ok_or("day 请写 YYYY-MM-DD")?;
    let found = select(jobs::jobs(c,today)?, |j| j.id, |j| format!("{} {}",j.company,j.position.as_deref().unwrap_or("")), a,"job")?;
    let step = step.map(|status_id| jobs::Step { status_id, done: !undo, done_on: (!undo).then_some(day) });
    Ok(some(found.into_iter().map(|j| Op::EditJob { id: j.id, patch: base.clone(), step: step.clone(), append: note.clone(), follow_up }).collect()))
}

// ---------- 摸鱼读读 · 好奇看看 ----------

fn work_module(a: &Value) -> Result<&'static str, String> {
    match text(a, "kind", 10).as_deref() {
        Some("book" | "书") => Ok("books"),
        Some("film" | "影视" | "电影" | "剧") => Ok("films"),
        _ => Err("没说是书（book）还是影视（film）".into()),
    }
}

fn works(c: &Connection, module: &str) -> Result<Vec<(i64, String)>, String> {
    Ok(if module == "books" {
        books::list(c)?.into_iter().map(|b| (b.id, b.title)).collect()
    } else {
        films::list(c)?.into_iter().map(|f| (f.id, f.title)).collect()
    })
}

/// todo | doing | done.
fn work_status(a: &Value) -> Option<&'static str> {
    text(a, "status", 10).and_then(|s| match s.as_str() {
        "todo" | "想读" | "想看" => Some("todo"),
        "doing" | "在读" | "在看" => Some("doing"),
        "done" | "读完" | "看完" | "已读" | "已看" => Some("done"),
        _ => None,
    })
}

/// 1–5 stars.
fn rating(a: &Value) -> Option<i64> {
    a.get("rating").and_then(|r| r.as_i64().or_else(|| r.as_f64().map(|f| f.round() as i64))).filter(|r| (1..=5).contains(r))
}

fn add_work(c: &Connection, a: &Value, today: &str) -> Result<Plan, String> {
    let module = work_module(a)?;
    let title = text(a, "title", 200).map(|t| t.trim_matches(['《', '》']).to_string()).ok_or("没说名称")?;
    if works(c, module)?.iter().any(|(_, t)| norm(t) == norm(&title)) {
        return Err(format!("「{title}」已经在{}里了：要改状态、星级就用 pomelo_write_work（action=edit）", if module == "books" { "摸鱼读读" } else { "好奇看看" }));
    }
    let mut patch = json!({ "title": title });
    let status = work_status(a);
    // a year only once finished; finished without one: this year
    let year = match status {
        Some("todo" | "doing") => None,
        s => text(a, "year", 4).filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && ("1900".."2101").contains(&y.as_str())).or_else(|| (s == Some("done")).then(|| today[..4].to_string())),
    };
    let creator = if module == "books" { "author" } else { "director" };
    for (k, v) in [(creator, text(a, "creator", 100)), ("country", text(a, "country", 30)), ("status", status.map(String::from)), ("finishedYear", year)] {
        if let Some(v) = v {
            patch[k] = json!(v);
        }
    }
    if let Some(k) = pick(text(a, "type", 20), &kind_names(c, module)?) {
        patch["kindId"] = json!(k);
    }
    if let Some(r) = rating(a) {
        patch["rating"] = json!(r);
    }
    one(Op::AddWork { module: module.into(), patch })
}

fn edit_work(c: &Connection, a: &Value) -> Result<Plan, String> {
    let module = work_module(a)?;
    let title = text(a, "title", 200).ok_or("没说是哪一本 / 哪一部")?;
    let mut patch = json!({});
    if let Some(t) = text(a, "new_title", 200) {
        patch["title"] = json!(t.trim_matches(['《', '》']));
    }
    if let Some(v) = text(a, "creator", 100) {
        patch[if module == "books" { "author" } else { "director" }] = json!(v);
    }
    if let Some(v) = text(a, "country", 50) {
        patch["country"] = json!(v);
    }
    if let Some(k) = text(a, "type", 20) {
        let id = pick(Some(k.clone()), &kind_names(c, module)?).ok_or_else(|| format!("没有叫「{k}」的类型"))?;
        patch["kindId"] = json!(id);
    }
    if let Some(s) = work_status(a) {
        patch["status"] = json!(s);
    }
    if let Some(r) = rating(a) {
        patch["rating"] = json!(r);
    }
    if let Some(y) = text(a, "year", 4).filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit())) {
        patch["finishedYear"] = json!(y);
    }
    if patch.as_object().is_some_and(|o| o.is_empty()) {
        return Err("没说要改什么（名称、作者或导演、国家、类型、状态、星级、年份）".into());
    }
    let found = fit(works(c, module)?, |w| w.1.clone(), title.trim_matches(|c| c == '《' || c == '》'));
    if found.is_empty() {
        return Err(format!("{}里没有「{title}」：要新加就用 pomelo_write_work（action=add），不确定就问 Elen", if module == "books" { "摸鱼读读" } else { "好奇看看" }));
    }
    Ok(some(found.into_iter().map(|(id, _)| Op::EditWork { module: module.into(), id, patch: patch.clone() }).collect()))
}

// ---------- 随意画画 ----------

fn finish_lesson(c: &Connection, a: &Value) -> Result<Plan, String> {
    let (course, lesson) = (text(a, "course", 100), text(a, "lesson", 100));
    let mut patch = json!({"status":a["status"].as_str().unwrap_or("done")});
    if !a["note"].is_null() { patch["note"] = a["note"].clone(); }
    if patch["status"] != "done" { patch["finishedMonth"] = Value::Null; }
    if let Some(id) = a["id"].as_i64() {
        if course.is_some() || lesson.is_some() { return Err("已写 id，请去掉 course、lesson".into()) }
        return one(Op::EditLesson { id, patch });
    }
    if course.is_none() && lesson.is_none() {
        return Err("没说是哪门课、哪一节".into());
    }
    let only_open = patch["status"] == "done" && a["note"].is_null();
    if !only_open && lesson.is_none() && patch["status"] != "done" { return Err("改状态请指定 lesson 或 id".into()) }
    let all = drawing::courses(c)?;
    let names = joined(all.iter().map(|x| x.name.clone()).collect());
    let courses = match &course {
        Some(q) => fit(all, |x| x.name.clone(), q),
        None => all,
    };
    if courses.is_empty() {
        return Err(format!("没有叫「{}」的课程（有：{names}）", course.unwrap_or_default()));
    }
    let mut ops = vec![];
    for co in &courses {
        let open: Vec<drawing::Lesson> = drawing::lessons(c, co.id)?.into_iter().filter(|l| (!only_open && lesson.is_some()) || l.status != crate::modules::common::Status::Done).collect();
        let picked: Vec<drawing::Lesson> = match &lesson {
            Some(q) => {
                // 「第 3 课」「3」 → the lesson numbered 3, else by its title
                let num = norm(q).trim_start_matches('第').trim_end_matches(['课', '节']).to_string();
                let by_code: Vec<drawing::Lesson> = open.iter().filter(|l| l.code.as_deref().is_some_and(|x| norm(x) == num)).cloned().collect();
                if by_code.is_empty() { fit(open, |l| format!("{} {}", l.code.clone().unwrap_or_default(), l.title), q) } else { by_code }
            }
            // a lesson not named: the next one not done yet
            None => open.into_iter().take(1).collect(),
        };
        ops.extend(picked.into_iter().map(|l| Op::EditLesson { id: l.id, patch: patch.clone() }));
    }
    if ops.is_empty() {
        if !only_open { return Err("没找到课节，请核对 lesson".into()) }
        return Err(format!("只找未完成课节，没找到「{}」：请问 Elen 是哪一节", [course, lesson].into_iter().flatten().collect::<Vec<_>>().join(" ")));
    }
    Ok(some(ops))
}

// ---------- 出门走走 ----------

fn add_trip(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let mut patch = json!({ "name": text(a, "name", 100).ok_or("没说出行的名称")? });
    if !a["depart_on"].is_null() {
        patch["departOn"] = json!(dates(a,&["depart_on"],question,today).remove(0).ok_or("depart_on 请写 YYYY-MM-DD")?);
    }
    if !a["note"].is_null() { patch["note"] = a["note"].clone(); }
    let templates: Vec<(i64, String)> = packing::templates(c)?.into_iter().map(|t| (t.id, t.name)).collect();
    let template = pick(text(a,"template",60),&templates);
    if !a["template"].is_null() && template.is_none() { return Err("template 请写已有模板".into()) }
    one(Op::AddTrip { patch, template })
}

fn edit_trip(c: &Connection, a: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let (add, pack) = (list(a, "add"), list(a, "pack"));
    let (unpack, remove) = (list(a,"unpack"),list(a,"remove"));
    let mut patch = json!({});
    if let Some(n) = text(a, "name", 100) {
        patch["name"] = json!(n);
    }
    if !a["depart_on"].is_null() {
        patch["departOn"] = json!(dates(a,&["depart_on"],question,today).remove(0).ok_or("depart_on 请写 YYYY-MM-DD")?);
    }
    if !a["note"].is_null() { patch["note"] = a["note"].clone(); }
    let edits = patch.as_object().is_some_and(|o| !o.is_empty());
    if add.is_empty() && pack.is_empty() && unpack.is_empty() && remove.is_empty() && !edits {
        return Err("没说要改名称、出发日期或加上、装好哪些东西".into());
    }
    let trips = packing::trips(c)?;
    // not named: the trips still ahead (else the newest)
    let found = match text(a, "trip", 100) {
        _ if !a["id"].is_null() => select(trips, |t| t.id, |t| t.name.clone(), a, "trip")?,
        Some(q) => fit(trips, |t| t.name.clone(), &q),
        None => {
            let ahead: Vec<packing::Trip> = trips.iter().filter(|t| t.depart_on.as_deref().is_none_or(|d| d >= today)).cloned().collect();
            if ahead.is_empty() { trips.into_iter().take(1).collect() } else { ahead }
        }
    };
    if found.is_empty() {
        return Err("没找到这次出行：请问 Elen 是哪一次".into());
    }
    let mut plan = Plan::default();
    let mut missing: Vec<String> = vec![];
    'trips: for t in found {
        let items = packing::items(c, packing::List::Trip, t.id)?;
        let mut new: Vec<String> = vec![];
        for n in &add {
            if !items.iter().any(|i| norm(&i.name) == norm(n)) && !new.iter().any(|x| norm(x) == norm(n)) {
                new.push(n.clone());
            }
        }
        let mut packed: Vec<(i64, String)> = vec![];
        for n in &pack {
            let open: Vec<&packing::Item> = items.iter().filter(|i| i.packed != Some(true) && !packed.iter().any(|p| p.0 == i.id)).collect();
            match fit(open, |i| i.name.clone(), n).first() {
                Some(i) => packed.push((i.id, i.name.clone())),
                None if !missing.contains(n) => missing.push(n.clone()),
                None => {}
            }
        }
        let mut extra = vec![];
        let (mut undone,mut removed) = (vec![],vec![]);
        for (names,label,ids) in [(&unpack,"取消装好",&mut undone),(&remove,"去掉",&mut removed)] {
            let mut matched = vec![];
            for n in names {
                let found = fit(items.iter().collect(), |i| i.name.clone(), n);
                let [i] = found.as_slice() else { continue 'trips };
                if label == "取消装好" && i.packed != Some(true) { continue 'trips }
                if packed.iter().any(|p| p.0 == i.id) || ids.contains(&i.id) { return Err(format!("「{n}」请只写一个动作")) }
                ids.push(i.id);
                matched.push(i.name.clone());
            }
            if !matched.is_empty() { extra.push(Field { label: label.into(), before: None, after: matched.join("、"), long: false }); }
        }
        if undone.iter().any(|id| removed.contains(id)) { return Err("同一件物品不能同时 unpack 和 remove".into()) }
        if new.is_empty() && packed.is_empty() && extra.is_empty() && !edits { continue; }
        if !new.is_empty() {
            extra.push(Field { label: "加上".into(), before: None, after: new.join("、"), long: false });
        }
        if !packed.is_empty() {
            extra.push(Field { label: "装好".into(), before: None, after: packed.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join("、"), long: false });
        }
        plan.ops.push((Op::EditTrip { id: t.id, patch: edits.then(|| patch.clone()), add: new, pack: packed.into_iter().map(|p| p.0).collect(), unpack: undone, remove: removed }, extra));
    }
    if !missing.is_empty() {
        plan.note = Some(format!("清单里没找到（或已经装好了）：{}", missing.join("、")));
    }
    if plan.ops.is_empty() {
        if !unpack.is_empty() || !remove.is_empty() { return Err("请核对物品全名，unpack 只能选已装好的物品".into()) }
        return Err(plan.note.unwrap_or_else(|| "要加的都已经在清单里了".into()));
    }
    plan.more = plan.ops.len().saturating_sub(MAX);
    plan.ops.truncate(MAX);
    Ok(plan)
}

// ---------- 念念不忘 ----------

fn add_note(a: &Value) -> Result<Plan, String> {
    let content = text(a, "content", notes::MAX_CHARS).ok_or("没说笔记写什么")?;
    one(Op::AddNote { patch: json!({ "content": content, "pinned":a["pinned"] }) })
}

fn edit_note(c: &Connection, a: &Value) -> Result<Plan, String> {
    let id = a["id"].as_i64();
    let find = text(a,"find",100).unwrap_or_default();
    if id.is_none() && find.is_empty() { return Err("请写 id 或 find".into()) }
    if id.is_some() && !find.is_empty() { return Err("id 和 find 只填一个".into()) }
    if !a["content"].is_null() && (!a["old"].is_null() || !a["new"].is_null()) { return Err("content 和 old/new 只写一组".into()) }
    if (id.is_some() || a["old"].as_str() == Some("")) && !a["new"].is_null() && a["old"].as_str().is_none_or(str::is_empty) { return Err("new 请配合 old".into()) }
    let content = text(a, "content", notes::MAX_CHARS);
    let new = a.get("new").and_then(Value::as_str).unwrap_or("");
    // 「押一付三改成押一付二」 given as find + new: the words found are the part replaced
    let old = a.get("old").and_then(Value::as_str).filter(|s| !s.is_empty()).or_else(|| (content.is_none() && a["new"].is_string()).then_some(find.as_str()));
    if content.is_none() && old.is_none() && a["pinned"].is_null() {
        return Err("没说要改成什么（改好后的全文 content，或者 old 换成 new）".into());
    }
    let mut found = match id {
        Some(id) => vec![notes::get(c,id)?],
        None => notes::list(c, &notes::Filter { q: Some(find.clone()), ..Default::default() })?,
    };
    if found.is_empty() {
        let all = notes::list(c, &notes::Filter::default())?;
        found = fit(all, |n| n.content.clone(), &find);
    }
    if let Some(o) = old {
        found.retain(|n| n.content.contains(o));
    }
    let ops: Vec<Op> = found
        .into_iter()
        .filter_map(|n| {
            let next = match (&content, old) {
                (Some(t), _) => t.clone(),
                (None, Some(o)) => n.content.replacen(o, new, 1),
                _ => n.content.clone(),
            };
            let mut patch = json!({});
            if !a["pinned"].is_null() { patch["pinned"] = a["pinned"].clone(); }
            if next != n.content { patch["content"] = json!(next); }
            (patch != json!({})).then_some(Op::EditNote { id: n.id, patch })
        })
        .collect();
    if ops.is_empty() {
        return Err(format!("没找到要改的笔记（含「{find}」{}）：请问 Elen 是哪一条", old.map(|o| format!("、写着「{o}」")).unwrap_or_default()));
    }
    Ok(some(ops))
}

// ---------- 见字如面 ----------

/// Characters of the unchanged text shown around a change.
const AROUND: usize = 60;

fn add_article(a: &Value) -> Result<Plan, String> {
    let content = text(a, "content", articles::MAX_CHARS).ok_or("没说文章写什么")?;
    one(Op::AddArticle { patch: json!({ "content": content, "pinned":a["pinned"], "archived":a["archived"] }) })
}

/// The part of a long text a change touches, with a little unchanged text around it (to the line's
/// start and end, at most AROUND characters each way): (before, after), cut ends marked 「…」.
pub fn changed_part(old: &str, new: &str) -> (String, String) {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        s += 1;
    }
    let mut start = p;
    while start > 0 && a[start - 1] != '\n' && p - start < AROUND {
        start -= 1;
    }
    let mut end = a.len() - s;
    while end < a.len() && a[end] != '\n' && end - (a.len() - s) < AROUND {
        end += 1;
    }
    let tail = a.len() - end;
    let cut = |v: &[char], from: usize, to: usize| format!("{}{}{}", if from > 0 { "…" } else { "" }, v[from..to].iter().collect::<String>(), if to < v.len() { "…" } else { "" });
    (cut(&a, start, end), cut(&b, start, b.len() - tail))
}

/// 润色 (old → new), 续写 (append, after a passage or at the end) or the whole new text of an article
/// 柚子 may read (by its 编号, else words of its title or text); the card shows the part that changes.
fn edit_article(c: &Connection, a: &Value) -> Result<Plan, String> {
    let id = a.get("id").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().trim_start_matches("编号").trim().parse().ok())));
    let find = text(a, "find", 100);
    let given = |k: &str| a.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let edit = Rewrite {
        content: text(a, "content", articles::MAX_CHARS),
        old: given("old"),
        new: a.get("new").and_then(Value::as_str).unwrap_or("").to_string(),
        append: given("append").map(|s| s.trim().to_string()),
        after: given("after"),
        pinned: a["pinned"].as_bool(), archived: a["archived"].as_bool(), restore: a["restore"] == true,
    };
    if !a["id"].is_null() && id.is_none() { return Err("id 请写文章编号".into()) }
    if id.is_some() && find.is_some() { return Err("id 和 find 只填一个".into()) }
    if edit.content.is_some() && (edit.old.is_some() || edit.append.is_some()) { return Err("content 和局部修改只写一组".into()) }
    if edit.after.is_some() && edit.append.is_none() { return Err("after 请配合 append".into()) }
    if !a["new"].is_null() && edit.old.is_none() { return Err("new 请配合 old".into()) }
    let metadata = edit.restore || edit.pinned.is_some() || edit.archived.is_some();
    if edit.restore && (edit.content.is_some() || edit.old.is_some() || edit.append.is_some()) { return Err("请先 restore，恢复后再改正文".into()) }
    if !metadata && edit.content.is_none() && edit.old.is_none() && edit.append.is_none() {
        return Err("没说要怎么改（润色：old 换成 new；续写：append，可以加 after；或者改好后的全文 content）".into());
    }
    if id.is_none() && find.is_none() {
        return Err("没说是哪一篇（编号 id，或标题里的字 find）".into());
    }
    let all = if edit.restore {
        articles::list(c,&articles::Filter { view: Some("trash".into()), id, ..Default::default() })?.into_iter()
            .filter(|s| !s.locked).map(|s| (s.id,s.title,String::new())).collect()
    } else { articles::readable(c)? };
    let found: Vec<(i64, String, String)> = match (id, &find) {
        (Some(id), _) => all.into_iter().filter(|x| x.0 == id).collect(),
        (None, Some(q)) => {
            let by_title = fit(all.clone(), |x| x.1.clone(), q);
            if by_title.is_empty() {
                let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
                all.into_iter().filter(|x| { let t = format!("{}\n{}", x.1, x.2).to_lowercase(); words.iter().all(|w| t.contains(w.as_str())) }).collect()
            } else {
                by_title
            }
        }
        (None, None) => vec![],
    };
    if found.is_empty() {
        if edit.restore { return Err("废纸篓里没有匹配的未加密文章，请核对 id 或 find".into()) }
        return Err(match id {
            Some(id) => format!("没有编号 {id} 的文章（加密的、废纸篓里的不能改，也可能已经删了）：请问 Elen 是哪一篇"),
            None => format!("没找到标题或正文含「{}」的文章：请问 Elen 是哪一篇", find.unwrap_or_default()),
        });
    }
    let mut ops: Vec<(Op, Vec<Field>)> = vec![];
    for (id, _, text) in &found {
        let Some(next) = edit.apply(text) else { continue };
        if &next == text {
            if metadata { ops.push((Op::EditArticle { id: *id, edit: edit.clone() }, vec![])); }
            continue;
        }
        let (before, after) = changed_part(text, &next);
        ops.push((Op::EditArticle { id: *id, edit: edit.clone() }, vec![Field { label: "内容".into(), before: Some(before), after, long: true }]));
    }
    if ops.is_empty() {
        let clip = |s: &Option<String>| s.as_deref().map(|x| x.chars().take(30).collect::<String>());
        let what = [clip(&edit.old).map(|o| format!("写着「{o}」")), clip(&edit.after).map(|x| format!("有「{x}」这段"))].into_iter().flatten().collect::<Vec<_>>().join("、");
        return Err(if what.is_empty() { "改了和原来一样，不用改".into() } else { format!("找到的文章里没有{what}的地方：先用 pomelo_articles 的 read 读原文，照原文抄") });
    }
    let more = ops.len().saturating_sub(MAX);
    ops.truncate(MAX);
    Ok(Plan { ops, more, note: None })
}
