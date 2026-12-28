//! 五花八门 / 循序渐进: keep the module and parent ids through confirmation.

use super::*;
use crate::modules::{custom::{self, Template}, lists, progress};

pub const TOOL: &str = "pomelo_write_item";

pub fn definition(access: &Access) -> Option<Value> {
    if access.made_offered(Template::List).is_empty() && access.made_offered(Template::Progress).is_empty() { return None }
    let s = json!({"type":"string"});
    Some(json!({"type":"function","function":{"name":TOOL,"description":"提议记或改自建模块里的条目和课程\n- 清单用 name、fields\n- 进度用 course 指课程、title 写条目名，新建课程用 object=course 和 name","parameters":{"type":"object","required":["module","action"],"properties":{
        "action":{"type":"string","enum":["add","edit"]}, "module":{"type":"string","description":"模块名"}, "object":{"type":"string","enum":["item","course","lesson"],"description":"默认条目"},
        "find":{"type":"string","description":"原名称"}, "id":{"type":"integer"}, "name":s, "fields":{"type":"object","description":"字段名到值"},
        "course":s, "code":s, "title":s, "kind":s, "note":s, "status":{"type":"string","enum":["todo","doing","done"]},
        "finished_month":{"type":"string","description":"YYYY-MM"}, "replace":{"type":"string","description":REPLACE}
    }}}}))
}

pub fn plan(c: &Connection, a: &Value, _question: &str, _today: &str) -> Result<make::Plan, String> {
    let name = a["module"].as_str().ok_or("请写模块名 module")?.trim();
    let m = custom::all(c)?.into_iter().find(|m| m.name == name).ok_or("请填写已有自建模块的完整名称")?;
    let add = match a["action"].as_str() {
        Some("add") => true,
        Some("edit") => false,
        _ => return Err("action 请写 add 或 edit".into()),
    };
    if !a["object"].is_null() && !a["object"].is_string() { return Err("object 请写 item、course 或 lesson".into()) }
    let course = match (m.template, a["object"].as_str().unwrap_or("item")) {
        (Template::Progress, "course") => true,
        (Template::Progress, "lesson") | (_, "item") => false,
        _ => return Err("清单用 item，进度用 course 或 lesson".into()),
    };
    let mut patch = json!({});
    let allowed: &[&str] = match m.template {
        Template::List => &["name","fields"],
        Template::Progress if course => &["name","note"],
        Template::Progress => &["course","title","kind","status","finished_month","code","note"],
    };
    for (k,v) in a.as_object().unwrap() {
        if v.is_null() || matches!(k.as_str(), "action"|"module"|"object"|"id"|"find"|"replace") { continue }
        if !allowed.contains(&k.as_str()) { return Err(format!("这里不能写 {k}，可写 {}", allowed.join("、"))) }
        match k.as_str() {
            "course" if !v.is_string() => return Err("course 请写课程名".into()),
            "course" => (),
            "fields" => {
                let fs = lists::fields(c, m.id)?;
                let mut values = json!({});
                for (key, value) in v.as_object().ok_or("fields 请写成字段名到值的对象")? {
                    let f = fs.iter().find(|f| f.name == *key).ok_or_else(|| format!("没有「{key}」，字段有 {}", joined(fs.iter().map(|f| f.name.clone()).collect())))?;
                    values[f.id.to_string()] = value.clone(); // lists::merged calls clean_value
                }
                patch["values"] = values;
            }
            "kind" => {
                let ks = kinds::list(c, &m.key)?;
                patch["kindId"] = json!(ks.iter().find(|x| v == &x.name).ok_or_else(|| format!("类型请选择 {}", joined(ks.iter().map(|x| x.name.clone()).collect())))?.id);
            }
            "finished_month" => patch["finishedMonth"] = v.clone(),
            _ => patch[k] = v.clone(),
        }
    }
    let mut ids = vec![None];
    if m.template == Template::List {
        if !add { ids = make::select(lists::items(c,m.id)?, |i| i.id, |i| i.name.clone(), a, "find")?.into_iter().map(|i| Some(i.id)).collect(); }
    } else if course {
        patch["isCourse"] = json!(true);
        if !add { ids = make::select(progress::courses(c,m.id)?, |i| i.id, |i| i.name.clone(), a, "find")?.into_iter().map(|i| Some(i.id)).collect(); }
    } else {
        if matches!(a["status"].as_str(),Some("doing"|"todo")) {
            if !a["finished_month"].is_null() { return Err("未完成请去掉 finished_month".into()) }
            patch["finishedMonth"] = Value::Null;
        }
        let mut courses = progress::courses(c, m.id)?;
        if let Some(q) = a["course"].as_str() { courses = make::fit(courses, |i| i.name.clone(), q); }
        if add {
            if a["course"].is_null() || courses.len() != 1 { return Err("course 请写一门已有课程的完整名称".into()) }
            patch["courseId"] = json!(courses[0].id);
        } else {
            let mut lessons = vec![];
            for co in courses { lessons.extend(progress::lessons(c, co.id)?); }
            ids = make::select(lessons, |i| i.id, |i| i.title.clone(), a, "find")?.into_iter().map(|i| Some(i.id)).collect();
        }
    }
    Ok(make::some(ids.into_iter().map(|id| Op::Item { module: m.key.clone(), id, patch: patch.clone() }).collect()))
}

pub fn apply(c: &Connection, op: &Op, _today: &str) -> Result<ops::Written, String> {
    let Op::Item { module, id, patch } = op else { unreachable!() };
    let m = custom::by_key(c,module).ok_or("找不到这个模块")?;
    let mut p = patch.clone();
    let obj = p.as_object_mut().unwrap();
    let wrong = "编号不属于这个模块";
    if m.template == Template::List {
        let item = if let Some(id) = id {
            if lists::item(c,*id)?.module_id != m.id { return Err(wrong.into()) }
            lists::update_item(c,*id,ops::patch(&p)?)?
        } else { lists::create_item(c,m.id,ops::patch(&p)?)? };
        Ok(ops::rec(module,"list_item",item.id,None,None))
    } else if obj.remove("isCourse").is_some() {
        let co = if let Some(id) = id {
            if progress::course(c,*id)?.module_id != m.id { return Err(wrong.into()) }
            progress::update_course(c,*id,ops::patch(&p)?)?
        } else { progress::create_course(c,m.id,ops::patch(&p)?)? };
        Ok(ops::rec(module,"progress_course",co.id,None,None))
    } else {
        let co = match id {
            Some(id) => progress::lesson(c,*id)?.course_id,
            None => obj.remove("courseId").and_then(|v| v.as_i64()).ok_or("请指定课程")?,
        };
        if progress::course(c,co)?.module_id != m.id { return Err(wrong.into()) }
        let l = match id {
            Some(id) => progress::update_lesson(c,*id,ops::patch(&p)?)?,
            None => progress::create_lesson(c,co,ops::patch(&p)?)?,
        };
        if l.finished_month.is_some() && l.status.as_str() != "done" { return Err("写了 finished_month 就把 status 写成 done".into()) }
        Ok(ops::rec(module,"progress_lesson",l.id,Some(co),None))
    }
}
