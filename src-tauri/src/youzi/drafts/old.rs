//! A card stored before engine 1.7.0 keeps its request in the shape the engine took then; the engine takes only today's.
//! Unticking goes by the old lists (drafts.rs `list_key`: the item's `op` names one), then `convert` turns what is left
//! into today's request, right before the replay. The shapes: the engine's CHANGELOG 1.7.0 「App 升级要改什么」. Tools
//! not here kept their arguments. `youzi.db` keeps the old request as it is.
//! - Excel 编辑 / 格式 / 表格 / 图片: a list for each kind → `ops` with an `action`; `conditional`, `validation` and
//!   `add_pivots` stay.
//! - Excel 图表: `add` / `edit` / `delete` → `edits`; an old edit with new data becomes two (the data, then the looks). A
//!   series is always written `#N`: a name today may be read as a number, and with new data the order is the new data's.
//! - PDF: `plan` → its parts at the top.

use serde_json::{json, Map, Value};

/// Which chart a series' name is looked up in.
pub enum Chart<'a> {
    /// The file's `id`th on `sheet`.
    There { sheet: Option<&'a str>, id: u64 },
    /// The one these `edits` make (a new one; an old one with new data, and its new type).
    After(&'a [Value]),
}

/// (the old list, its action, its renamed fields)
type Kind = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

const EDIT: &[Kind] = &[
    ("changes", "set_cell", &[]),
    ("replace", "replace", &[]),
    ("fill", "fill", &[]),
    ("sort", "sort", &[]),
    ("notes", "set_note", &[]),
    ("links", "set_link", &[]),
    ("add_rows", "add_rows", &[("after", "after_row"), ("rows", "data")]),
    ("delete_rows", "delete_rows", &[("rows", "row_numbers")]),
    ("add_cols", "add_cols", &[("after", "after_col"), ("cols", "data")]),
    ("delete_cols", "delete_cols", &[("cols", "columns")]),
];
const FORMAT: &[Kind] = &[
    ("cells", "format_cells", &[]),
    ("columns", "set_column_width", &[("cols", "range")]),
    ("rows", "set_row_height", &[("rows", "range")]),
    ("freeze", "freeze", &[("cell", "range")]),
    ("merge", "merge", &[]),
    ("unmerge", "unmerge", &[]),
    ("filter", "filter", &[]),
];
const TABLE: &[Kind] = &[("add_tables", "add_table", &[]), ("edit_tables", "edit_table", &[("table", "id"), ("to", "name")]), ("delete_tables", "delete_table", &[]), ("delete_pivots", "delete_pivot", &[("pivot", "id")])];
const IMAGE: &[Kind] = &[("add", "add", &[]), ("replace", "replace", &[]), ("delete", "delete", &[])];

/// Today's request for a stored one (one already in today's shape: as it is). `series`: a chart's series names, in order.
pub fn convert(tool: &str, mut args: Value, series: &mut dyn FnMut(Chart) -> Result<Vec<String>, String>) -> Result<Value, String> {
    let Some(o) = args.as_object_mut() else { return Ok(args) };
    let kinds = match tool {
        "excel_edit" => EDIT,
        "excel_format" => FORMAT,
        "excel_table" => TABLE,
        "excel_image" => IMAGE,
        "excel_chart" => {
            charts(o, series)?;
            return Ok(args);
        }
        "pdf_edit" => {
            pdf(o);
            return Ok(args);
        }
        _ => return Ok(args),
    };
    let mut ops = vec![];
    for (list, action, renamed) in kinds {
        for entry in taken(o, list) {
            let mut op = Map::from_iter([("action".to_string(), json!(action))]);
            match entry {
                Value::Object(fields) => op.extend(fields.into_iter().map(|(k, v)| (renamed.iter().find(|(from, _)| *from == k).map_or(k, |(_, to)| to.to_string()), v))),
                // delete_tables: each the table's name
                name => {
                    op.insert("id".into(), name);
                }
            }
            ops.push(Value::Object(op));
        }
    }
    if !ops.is_empty() {
        o.insert("ops".into(), json!(ops));
    }
    Ok(args)
}

fn taken(o: &mut Map<String, Value>, list: &str) -> Vec<Value> {
    match o.remove(list) {
        Some(Value::Array(l)) => l,
        _ => vec![],
    }
}

fn charts(o: &mut Map<String, Value>, series: &mut dyn FnMut(Chart) -> Result<Vec<String>, String>) -> Result<(), String> {
    let default = o.get("sheet").and_then(Value::as_str).map(String::from);
    let mut edits = vec![];
    for action in ["add", "edit", "delete"] {
        for entry in taken(o, action) {
            let Value::Object(mut chart) = entry else { continue };
            let mut base = Map::new();
            for k in ["sheet", "at", "size"] {
                base.extend(chart.remove(k).map(|v| (k.to_string(), v)));
            }
            if action != "add" {
                base.extend(chart.remove("chart").map(|v| ("id".to_string(), v)));
            }
            let entry = |action: &str, chart: Option<Map<String, Value>>| {
                let mut e = base.clone();
                e.insert("action".into(), json!(action));
                e.extend(chart.map(|c| ("chart".to_string(), Value::Object(c))));
                Value::Object(e)
            };
            if action == "delete" {
                edits.push(entry(action, None));
                continue;
            }
            // the looks: what names a series, apart
            let styled = match chart.remove("series") {
                Some(Value::Array(l)) => l,
                _ => vec![],
            };
            let mut labels: Vec<Value> = chart.remove("data_labels").into_iter().collect();
            if let Some(Value::Object(axes)) = chart.remove("axes") {
                let axes: Vec<Value> = axes.into_iter().map(|(axis, mut a)| { a["axis"] = json!(axis); a }).collect();
                if !axes.is_empty() {
                    chart.insert("axes".into(), json!(axes));
                }
            }
            // the chart its series are counted in: one with new data as it is after, any other as it is in the file
            let data = if action == "add" {
                Some(entry(action, Some(chart.clone())))
            } else if chart.contains_key("data") || chart.contains_key("series_in") {
                let mut c: Map<String, Value> = ["data", "series_in"].iter().filter_map(|k| chart.remove(*k).map(|v| (k.to_string(), v))).collect();
                c.insert("series_match".into(), json!("position"));
                Some(entry("set_data", Some(c)))
            } else {
                None
            };
            let mut names: Option<Vec<String>> = None;
            let mut looks = vec![];
            for s in styled {
                let Value::Object(mut s) = s else { continue };
                let name = s.remove("name").and_then(|n| n.as_str().map(|n| n.trim().to_string())).filter(|n| !n.is_empty());
                let n = match (s.remove("index").and_then(|i| i.as_u64()), name) {
                    (Some(n), _) => n,
                    (None, None) => return Err(lost("")),
                    (None, Some(name)) => {
                        if names.is_none() {
                            // (how many series the new data gives goes by the type it becomes: a pie has one)
                            let kind = chart.get("type").filter(|_| action == "edit").map(|t| entry(action, Some(Map::from_iter([("type".to_string(), t.clone())]))));
                            let after = data.clone().map(|a| {
                                let mut all: Vec<Value> = std::iter::once(a).chain(kind).collect();
                                if let Some(sheet) = &default {
                                    all.iter_mut().filter(|a| a.get("sheet").is_none()).for_each(|a| a["sheet"] = json!(sheet));
                                }
                                all
                            });
                            let of = match &after {
                                Some(after) => Chart::After(after),
                                None => Chart::There { sheet: base.get("sheet").and_then(Value::as_str).or(default.as_deref()), id: base.get("id").and_then(Value::as_u64).unwrap_or(0) },
                            };
                            names = Some(series(of).map_err(|_| lost(&name))?);
                        }
                        let same = |x: &&String| x.trim().to_lowercase() == name.to_lowercase();
                        let all = names.as_deref().unwrap_or_default();
                        match all.iter().filter(same).count() {
                            1 => all.iter().position(|x| same(&x)).unwrap_or(0) as u64 + 1,
                            _ => return Err(lost(&name)),
                        }
                    }
                };
                if let Some(Value::Object(mut l)) = s.remove("data_labels") {
                    l.insert("series".into(), json!(format!("#{n}")));
                    labels.push(Value::Object(l));
                }
                if !s.is_empty() {
                    s.insert("name".into(), json!(format!("#{n}")));
                    looks.push(Value::Object(s));
                }
            }
            if !looks.is_empty() {
                chart.insert("series".into(), json!(looks));
            }
            if !labels.is_empty() {
                chart.insert("labels".into(), json!(labels));
            }
            edits.extend(data.filter(|_| action == "edit"));
            if !chart.is_empty() {
                edits.push(entry(action, Some(chart)));
            }
        }
    }
    if !edits.is_empty() {
        o.insert("edits".into(), json!(edits));
    }
    Ok(())
}

fn lost(name: &str) -> String {
    format!("认不出图表里的系列「{name}」：让柚子重新改一次")
}

fn pdf(o: &mut Map<String, Value>) {
    let Some(Value::Object(mut plan)) = o.remove("plan") else { return };
    for k in ["pages", "objects", "info"] {
        o.extend(plan.remove(k).map(|v| (k.to_string(), v)));
    }
    // (an empty outline: the file's is taken off)
    if let Some(Value::Array(roots)) = plan.remove("outline") {
        let mut flat = vec![];
        unfold(roots, 0, &mut flat);
        o.insert("outline".into(), json!(flat));
    }
    let fields: Vec<Value> = taken(&mut plan, "fill").iter().map(|f| json!({ "name": f["name"], (if f["value"].is_boolean() { "checked" } else { "text" }): f["value"] })).collect();
    if !fields.is_empty() {
        o.insert("fields".into(), json!(fields));
    }
    let removed = taken(&mut plan, "remove").into_iter().map(|mut m| { m["kind"] = json!("remove"); m });
    let marks: Vec<Value> = removed.chain(taken(&mut plan, "add").into_iter().map(mark)).collect();
    if !marks.is_empty() {
        o.insert("marks".into(), json!(marks));
    }
}

fn unfold(entries: Vec<Value>, depth: u64, out: &mut Vec<Value>) {
    for mut e in entries {
        let children = e.as_object_mut().and_then(|e| e.remove("children"));
        e["depth"] = json!(depth);
        out.push(e);
        if let Some(Value::Array(c)) = children {
            unfold(c, depth + 1, out);
        }
    }
}

/// A mark to add: `[x, y]` for a point, `[x, y, 宽, 高]` for a box, eight numbers for a quad, `#RRGGBBAA` for a colour.
fn mark(m: Value) -> Value {
    let Value::Object(mut m) = m else { return m };
    let point = |p: &Value| json!([p["x"], p["y"]]);
    if let Some(r) = m.get_mut("rect") {
        *r = json!([r["x"], r["y"], r["width"], r["height"]]);
    }
    for q in m.get_mut("quads").and_then(Value::as_array_mut).into_iter().flatten() {
        *q = ["topLeft", "topRight", "bottomLeft", "bottomRight"].iter().flat_map(|p| [q[*p]["x"].clone(), q[*p]["y"].clone()]).collect();
    }
    for p in m.get_mut("strokes").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_array_mut).flatten() {
        *p = point(p);
    }
    if let Some(size) = m.remove("fontSize") {
        m.insert("font_size".into(), size);
    }
    if let Some(shape) = m.remove("shape") {
        for k in ["start", "end"] {
            if shape[k].is_object() {
                m.insert(k.into(), point(&shape[k]));
            }
        }
        m.insert("shape".into(), shape["kind"].clone());
    }
    for k in ["stroke", "border"] {
        if let Some(line) = m.remove(k).filter(Value::is_object) {
            m.insert("line_width".into(), line["width"].clone());
            m.insert("line_color".into(), line["color"].clone());
        }
    }
    for k in ["color", "line_color", "fill"] {
        if let Some(c) = m.get_mut(k).filter(|c| c.is_object()) {
            let part = |k: &str, none: f64| (c[k].as_f64().unwrap_or(none).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            *c = json!(format!("#{:02X}{:02X}{:02X}{:02X}", part("red", 0.0), part("green", 0.0), part("blue", 0.0), part("alpha", 1.0)));
        }
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests;
