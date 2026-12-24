//! Cards stored before engine 1.7.0 (their requests in the old shape, put into youzi.db as Pomelo wrote them then):
//! shown, unticked by the old lists, turned into today's request, replayed by the installed `engine`.

use super::super::tests::{bench, sheet, unzip, value, who, Bench};
use super::super::{job, series_of};
use super::*;
use engine_excel::Value as Data;
use rusqlite::params;

/// A stored card's one step: `items` as the old engine gave them ((`op`, `index`, `shared`)).
fn stored(tag: &str, name: &str, bytes: &[u8], kind: &str, tool: &str, args: &Value, items: &[(&str, i64, &[(&str, i64)])]) -> Option<Bench> {
    let b = bench(&format!("old-{tag}"), name, bytes)?;
    b.c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, held) VALUES (?1, ?2, ?3, ?4, ?5, 1, 'dev')", params![b.run, b.files[0].path, name, kind, crate::youzi::pdf::sha256_hex(bytes)]).unwrap();
    b.c.execute("INSERT INTO file_edit_steps (run_id, step, tool, args) VALUES (?1, 1, ?2, ?3)", params![b.run, tool, args.to_string()]).unwrap();
    for (i, (op, index, shared)) in items.iter().enumerate() {
        let shared: Vec<Value> = shared.iter().map(|(op, index)| json!({ "op": op, "index": index })).collect();
        let payload = json!({ "op": op, "index": index, "kind": "cell", "sheet": "表", "at": "B3", "status": "ok", "text": format!("{op} 第 {index} 条"), "before": "旧", "after": "新", "shared": shared });
        b.c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, label, before, after, payload, step) VALUES (?1, ?2, 1, ?3, '旧', '新', ?4, 1)", params![b.run, i as i64, format!("{op} 第 {index} 条"), payload.to_string()]).unwrap();
    }
    Some(b)
}

/// The step's request as the engine gets it, without the unticked positions.
fn request(b: &Bench, off: &[i64]) -> Result<Value, String> {
    let keep: Vec<i64> = b.all().into_iter().filter(|p| !off.contains(p)).collect();
    let job = job(&b.c, b.run, &keep)?.unwrap();
    let (_, tool, args) = job.steps[0].clone();
    convert(&tool, args, &mut |chart| series_of(&b.cat, job.original.as_deref(), chart, &who(), &|| false))
}

fn write(b: &Bench, off: &[i64]) -> Vec<u8> {
    let keep: Vec<i64> = b.all().into_iter().filter(|p| !off.contains(p)).collect();
    let written = b.write(&keep).unwrap();
    assert!(written.state == "written" && written.undoable, "{written:?}");
    b.original()
}

/// Every item of an old card shows what it did and can be unticked.
fn shows(b: &Bench) {
    let card = b.card();
    assert!(card.items.iter().all(|i| !i.locked && i.step == Some(1) && i.label.as_deref().is_some_and(|l| l.contains("条")) && i.before == "旧" && i.after == "新"), "{:?}", card.items);
}

fn text(s: &str) -> Data {
    Data::Text(s.into())
}

#[test]
fn excel_edit() {
    let rows: String = (1..=12).map(|r| format!("项{r:02},{r},x{r}\n")).collect();
    let book = |tag: &str, args: Value, items: &[(&str, i64, &[(&str, i64)])]| stored(tag, "预算.xlsx", &plain(&rows), "excel", "excel_edit", &args, items);
    // all the lists that fit one batch: the second 改格子, the first 批注 and the 加列 unticked, by the old lists
    let args = json!({
        "sheet": "数据",
        "changes": [{ "cell": "B1", "value": "100" }, { "cell": "B2", "value": "200" }, { "cell": "B3", "value": "300" }],
        "replace": [{ "find": "x5", "with": "y5" }],
        "fill": [{ "range": "B7:B8" }],
        "notes": [{ "cell": "A1", "text": "不要" }, { "cell": "A2", "text": "要" }],
        "links": [{ "cell": "A3", "url": "https://example.com" }],
        "add_rows": [{ "after": 10, "rows": [["新的", "7", "z"]] }],
        "delete_rows": [{ "rows": [4] }],
        "add_cols": [{ "after": "B", "cols": [["甲", "乙"]], "from_row": 1 }],
    });
    let items: &[(&str, i64, &[(&str, i64)])] = &[("changes", 0, &[]), ("changes", 1, &[]), ("changes", 2, &[]), ("replace", 0, &[]), ("fill", 0, &[]), ("notes", 0, &[]), ("notes", 1, &[]), ("links", 0, &[]), ("add_rows", 0, &[]), ("delete_rows", 0, &[]), ("add_cols", 0, &[])];
    let Some(b) = book("edit", args, items) else { return };
    shows(&b);
    assert_eq!(request(&b, &[1, 5, 10]).unwrap(), json!({ "sheet": "数据", "ops": [
        { "action": "set_cell", "cell": "B1", "value": "100" },
        { "action": "set_cell", "cell": "B3", "value": "300" },
        { "action": "replace", "find": "x5", "with": "y5" },
        { "action": "fill", "range": "B7:B8" },
        { "action": "set_note", "cell": "A2", "text": "要" },
        { "action": "set_link", "cell": "A3", "url": "https://example.com" },
        { "action": "add_rows", "after_row": 10, "data": [["新的", "7", "z"]] },
        { "action": "delete_rows", "row_numbers": [4] },
    ] }));
    let (v, _) = sheet(&write(&b, &[1, 5, 10]), "数据");
    // row 4 is gone: what was below is one up
    assert_eq!([(1, 2), (2, 2), (3, 2), (4, 3), (10, 1)].map(|(r, c)| value(&v, r, c)), [Data::Number(100.0), Data::Number(2.0), Data::Number(300.0), text("y5"), text("新的")]);
    // the columns, a sort: the rest of the old names
    let args = json!({ "sheet": "数据", "add_cols": [{ "after": "B", "cols": [["甲", "乙"]], "from_row": 1 }], "delete_cols": [{ "cols": ["C"] }] });
    let Some(b) = book("cols", args, &[("add_cols", 0, &[]), ("delete_cols", 0, &[])]) else { return };
    assert_eq!(request(&b, &[]).unwrap()["ops"], json!([{ "action": "add_cols", "after_col": "B", "data": [["甲", "乙"]], "from_row": 1 }, { "action": "delete_cols", "columns": ["C"] }]));
    let (v, _) = sheet(&write(&b, &[]), "数据");
    assert_eq!([value(&v, 1, 3), value(&v, 2, 3), value(&v, 1, 4)], [text("甲"), text("乙"), Data::Empty]);
    let args = json!({ "sort": [{ "sheet": "数据", "range": "A1:C12", "header": false, "by": [{ "column": "B", "descending": true }] }] });
    let Some(b) = book("sort", args, &[("sort", 0, &[])]) else { return };
    let (v, _) = sheet(&write(&b, &[]), "数据");
    assert_eq!(value(&v, 1, 1), text("项12"));
    // unticked down to nothing: refused, as before
    let Some(b) = book("none", json!({ "changes": [{ "cell": "B1", "value": "1" }] }), &[("changes", 0, &[])]) else { return };
    assert_eq!(b.write(&[]).unwrap_err(), "至少勾上一处");
}

/// A plain sheet 「数据」 of comma-separated rows, numbers as numbers.
fn plain(rows: &str) -> Vec<u8> {
    let cat = crate::youzi::skills::enginekit::carding_for_tests().unwrap();
    let rows: Vec<Vec<&str>> = rows.lines().map(|l| l.split(',').collect()).collect();
    let made = crate::youzi::skills::enginekit::call_with(&cat, "excel_create", &json!({ "name": "数据", "sheets": [{ "name": "数据", "rows": rows }] }), &[], &Default::default(), who(), false, &|| false).unwrap();
    let engine_core::runtime::Called::Done(out) = made else { panic!("excel_create") };
    std::fs::read(super::super::output(&out).unwrap().1).unwrap()
}

#[test]
fn excel_format() {
    let args = json!({
        "sheet": "数据",
        "cells": [{ "range": "A1:C1", "bold": true }, { "range": "A2:C2", "italic": true }],
        "columns": [{ "cols": "B:B", "width": 30 }],
        "rows": [{ "rows": "1:1", "height": 40 }],
        "freeze": [{ "cell": "A2" }],
        "merge": [{ "range": "A5:B5" }],
        "filter": [{ "range": "A1:C3" }],
        "conditional": [{ "range": "B1:B3", "type": "cell", "operator": ">", "value": "1", "bold": true }, { "range": "B1:B3", "type": "cell", "operator": ">", "value": "2", "bold": true }],
        "validation": [{ "range": "C1", "type": "list", "list": ["a", "b"] }],
    });
    let items: &[(&str, i64, &[(&str, i64)])] = &[("cells", 0, &[]), ("cells", 1, &[]), ("columns", 0, &[]), ("rows", 0, &[]), ("freeze", 0, &[]), ("merge", 0, &[]), ("filter", 0, &[]), ("conditional", 0, &[]), ("conditional", 1, &[]), ("validation", 0, &[])];
    let rows = "名,1,a\n乙,2,b\n丙,3,c\n丁,4,d\n戊,,e\n";
    let Some(b) = stored("format", "预算.xlsx", &plain(rows), "excel", "excel_format", &args, items) else { return };
    shows(&b);
    // the italic row and the first condition off
    let new = request(&b, &[1, 7]).unwrap();
    assert_eq!(new["ops"], json!([
        { "action": "format_cells", "range": "A1:C1", "bold": true },
        { "action": "set_column_width", "range": "B:B", "width": 30 },
        { "action": "set_row_height", "range": "1:1", "height": 40 },
        { "action": "freeze", "range": "A2" },
        { "action": "merge", "range": "A5:B5" },
        { "action": "filter", "range": "A1:C3" },
    ]));
    assert_eq!((new["conditional"].as_array().map(Vec::len), &new["conditional"][0]["value"], new["validation"].as_array().map(Vec::len)), (Some(1), &json!("2"), Some(1)));
    let bytes = write(&b, &[1, 7]);
    let part = |p: &str| String::from_utf8_lossy(&unzip(&bytes, p)).to_string();
    let (xml, styles) = (part("xl/worksheets/sheet1.xml"), part("xl/styles.xml"));
    assert!(styles.contains("<b") && !styles.contains("<i/>") && !styles.contains("<i val"), "{styles}");
    for has in ["width=\"30", "ht=\"40", "ySplit=\"1\"", "ref=\"A5:B5\"", "autoFilter", "dataValidation"] {
        assert!(xml.contains(has), "{has}: {xml}");
    }
    assert_eq!(xml.matches("<cfRule").count(), 1, "{xml}");
    let Some(b) = stored("unmerge", "预算.xlsx", &bytes, "excel", "excel_format", &json!({ "sheet": "数据", "unmerge": [{ "range": "A5:B5" }] }), &[("unmerge", 0, &[])]) else { return };
    assert!(!String::from_utf8_lossy(&unzip(&write(&b, &[]), "xl/worksheets/sheet1.xml")).contains("mergeCell "));
}

#[test]
fn excel_table() {
    let book = plain("名,数,类\n甲,1,a\n乙,2,b\n丙,3,a\n");
    let args = json!({ "sheet": "数据", "add_tables": [{ "range": "A1:C4", "name": "表甲" }] });
    let Some(b) = stored("table-add", "预算.xlsx", &book, "excel", "excel_table", &args, &[("add_tables", 0, &[])]) else { return };
    assert_eq!(request(&b, &[]).unwrap()["ops"], json!([{ "action": "add_table", "range": "A1:C4", "name": "表甲" }]));
    let with = write(&b, &[]);
    assert!(String::from_utf8_lossy(&unzip(&with, "xl/tables/table1.xml")).contains("表甲"));
    // renamed and given a pivot; then the pivot and the table off
    let args = json!({ "sheet": "数据", "edit_tables": [{ "table": "表甲", "to": "明细" }], "add_pivots": [{ "source": "数据!A1:C4", "at": "数据!F2", "rows": ["类"], "values": [{ "field": "数", "fn": "sum" }] }] });
    let Some(b) = stored("table-edit", "预算.xlsx", &with, "excel", "excel_table", &args, &[("edit_tables", 0, &[]), ("add_pivots", 0, &[])]) else { return };
    shows(&b);
    // (the pivot unticked goes from its own list)
    assert_eq!(request(&b, &[1]).unwrap(), json!({ "sheet": "数据", "ops": [{ "action": "edit_table", "id": "表甲", "name": "明细" }] }));
    let renamed = write(&b, &[1]);
    assert!(String::from_utf8_lossy(&unzip(&renamed, "xl/tables/table1.xml")).contains("明细"));
    let args = json!({ "delete_tables": ["没有的", "明细"] });
    let Some(b) = stored("table-delete", "预算.xlsx", &renamed, "excel", "excel_table", &args, &[("delete_tables", 0, &[]), ("delete_tables", 1, &[])]) else { return };
    assert_eq!(request(&b, &[0]).unwrap(), json!({ "ops": [{ "action": "delete_table", "id": "明细" }] }));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(write(&b, &[0]))).unwrap();
    assert!(zip.by_name("xl/tables/table1.xml").is_err());
    assert_eq!(convert("excel_table", json!({ "delete_pivots": [{ "sheet": "透视", "pivot": "P1" }] }), &mut |_| unreachable!()).unwrap(), json!({ "ops": [{ "action": "delete_pivot", "sheet": "透视", "id": "P1" }] }));
}

#[test]
fn excel_image() {
    let logo = engine_excel::samples::logo_png();
    let dir = crate::db::tests::temp_dir("old-image-src");
    let png = dir.join("图.png");
    std::fs::write(&png, &logo).unwrap();
    let args = json!({ "sheet": "数据", "add": [{ "path": png, "at": "E2" }, { "path": png, "at": "E9" }] });
    let Some(b) = stored("image", "预算.xlsx", &plain("甲,1\n"), "excel", "excel_image", &args, &[("add", 0, &[]), ("add", 1, &[])]) else { return };
    shows(&b);
    assert_eq!(request(&b, &[0]).unwrap()["ops"], json!([{ "action": "add", "path": png, "at": "E9" }]));
    let with = write(&b, &[]);
    let anchors = |bytes: &[u8]| String::from_utf8_lossy(&unzip(bytes, "xl/drawings/drawing1.xml")).matches("<xdr:pic>").count();
    assert_eq!(anchors(&with), 2);
    let args = json!({ "sheet": "数据", "replace": [{ "image": 1, "path": png }], "delete": [{ "image": 2 }] });
    let Some(b) = stored("image-2", "预算.xlsx", &with, "excel", "excel_image", &args, &[("replace", 0, &[]), ("delete", 0, &[])]) else { return };
    assert_eq!(request(&b, &[]).unwrap()["ops"], json!([{ "action": "replace", "image": 1, "path": png }, { "action": "delete", "image": 2 }]));
    assert_eq!(anchors(&write(&b, &[])), 1);
}

/// The series of chart `n` with this colour, by name.
fn coloured(bytes: &[u8], n: usize, rgb: &str) -> Vec<String> {
    let xml = String::from_utf8_lossy(&unzip(bytes, &format!("xl/charts/chart{n}.xml"))).to_string();
    xml.split("<c:ser>").skip(1).filter(|s| s.split("</c:ser>").next().unwrap().contains(rgb)).filter_map(|s| s.split_once("<c:tx>")?.1.split_once("<c:v>")?.1.split_once("</c:v>").map(|(n, _)| n.to_string())).collect()
}

#[test]
fn excel_chart() {
    // the 销售 sheet: 收入 and 支出 a chart, a second chart
    let charts = engine_excel::samples::charts_xlsx();
    let args = json!({
        "sheet": "销售",
        "add": [{ "sheet": "销售", "at": "J30", "size": { "cols": 6, "rows": 12 }, "type": "column", "data": "A1:C13", "title": "新的", "axes": { "value": { "title": "元" }, "category": { "title": "月" } }, "data_labels": { "show": ["value"] }, "series": [{ "name": " 支出 ", "type": "line", "secondary": true, "color": "#ED7D31", "data_labels": { "show": [] } }] }],
        "edit": [{ "chart": 1, "title": "不要" }, { "chart": 1, "data": "A1:C8", "title": "改过", "series": [{ "index": 1, "color": "#112233" }] }],
        "delete": [{ "chart": 2 }],
    });
    let items: &[(&str, i64, &[(&str, i64)])] = &[("add", 0, &[]), ("edit", 0, &[]), ("edit", 1, &[]), ("delete", 0, &[])];
    let Some(b) = stored("chart", "图.xlsx", &charts, "excel", "excel_chart", &args, items) else { return };
    shows(&b);
    let new = request(&b, &[1]).unwrap();
    assert_eq!(new, json!({ "sheet": "销售", "edits": [
        { "action": "add", "sheet": "销售", "at": "J30", "size": { "cols": 6, "rows": 12 }, "chart": { "type": "column", "data": "A1:C13", "title": "新的", "axes": [{ "axis": "category", "title": "月" }, { "axis": "value", "title": "元" }], "labels": [{ "show": ["value"] }, { "series": "#2", "show": [] }], "series": [{ "name": "#2", "type": "line", "secondary": true, "color": "#ED7D31" }] } },
        { "action": "set_data", "id": 1, "chart": { "data": "A1:C8", "series_match": "position" } },
        { "action": "edit", "id": 1, "chart": { "title": "改过", "series": [{ "name": "#1", "color": "#112233" }] } },
        { "action": "delete", "id": 2 },
    ] }));
    // one old edit is two now: gone together
    assert!(request(&b, &[1, 2]).unwrap()["edits"].as_array().unwrap().iter().all(|e| e["id"] != 1));
    let bytes = write(&b, &[1]);
    assert_eq!(coloured(&bytes, 1, "112233"), ["收入"]);
    let first = String::from_utf8_lossy(&unzip(&bytes, "xl/charts/chart1.xml")).to_string();
    assert!(first.contains("改过") && first.contains("$B$8") && !first.contains("$B$13"), "{first}");
}

/// New data with the series the other way round: a name is counted in the new data, not the chart as it was.
#[test]
fn a_chart_series_is_counted_in_its_new_data() {
    let mut cells = vec![];
    for (c, v) in ["F1", "G1", "H1", "F2", "G2", "H2", "F3", "G3", "H3"].iter().zip(["月份", "支出", "收入", "1", "10", "20", "2", "15", "35"]) {
        cells.push(json!({ "cell": c, "value": v }));
    }
    let charts = engine_excel::samples::charts_xlsx();
    let Some(b) = stored("swap-data", "图.xlsx", &charts, "excel", "excel_edit", &json!({ "sheet": "销售", "changes": cells }), &[("changes", 0, &[])]) else { return };
    let swapped = write(&b, &[]);
    let edit = |tag: &str, args: Value| stored(tag, "图.xlsx", &swapped, "excel", "excel_chart", &args, &[("edit", 0, &[])]).unwrap();
    let b = edit("swap", json!({ "sheet": "销售", "edit": [{ "chart": 1, "data": "F1:H3", "series": [{ "name": "收入", "color": "#FF0011" }] }] }));
    assert_eq!(request(&b, &[]).unwrap()["edits"][1]["chart"]["series"], json!([{ "name": "#2", "color": "#FF0011" }]));
    assert_eq!(coloured(&write(&b, &[]), 1, "FF0011"), ["收入"]);
    // its data left alone: as the chart is
    let b = edit("same", json!({ "sheet": "销售", "edit": [{ "chart": 1, "series": [{ "name": "收入", "data_labels": { "show": ["value"] } }] }] }));
    assert_eq!(request(&b, &[]).unwrap()["edits"], json!([{ "action": "edit", "id": 1, "chart": { "labels": [{ "series": "#1", "show": ["value"] }] } }]));
    write(&b, &[]);
    // a name that is in neither: nothing written, and the card says why
    let b = edit("lost", json!({ "sheet": "销售", "edit": [{ "chart": 1, "data": "F1:H3", "series": [{ "name": "利润", "color": "#FF0011" }] }] }));
    assert_eq!(b.write(&b.all()).unwrap_err(), "第 1 步没成，没写：认不出图表里的系列「利润」：让柚子重新改一次");
    assert!(b.original() == swapped && b.card().state == "pending" && b.card().error.is_some());
}

/// A pie turned into columns with new data in two series: the second is named, though a pie would keep only the first.
#[test]
fn a_charts_series_are_counted_in_the_type_it_becomes() {
    let Some(cat) = crate::youzi::skills::enginekit::carding_for_tests() else { return };
    let dir = crate::db::tests::temp_dir("old-pie");
    let path = dir.join("图.xlsx");
    std::fs::write(&path, plain("月,收入,支出\n一月,10,4\n二月,20,8\n")).unwrap();
    let all = [super::super::Allowed { id: "图.xlsx".into(), path, artifact: None, kb: None }];
    let pie = json!({ "file": "图.xlsx", "edits": [{ "action": "add", "sheet": "数据", "at": "E2", "chart": { "type": "pie", "data": "A1:B3" } }] });
    let made = crate::youzi::skills::enginekit::call_with(&cat, "excel_chart", &pie, &all, &Default::default(), who(), false, &|| false).unwrap();
    let engine_core::runtime::Called::Done(out) = made else { panic!("excel_chart") };
    let pie = std::fs::read(super::super::output(&out).expect("a pie").1).unwrap();
    let args = json!({ "sheet": "数据", "edit": [{ "chart": 1, "type": "column", "data": "A1:C3", "series": [{ "name": "支出", "color": "#FF0011" }] }] });
    let b = stored("pie", "图.xlsx", &pie, "excel", "excel_chart", &args, &[("edit", 0, &[])]).unwrap();
    assert_eq!(request(&b, &[]).unwrap()["edits"], json!([
        { "action": "set_data", "id": 1, "chart": { "data": "A1:C3", "series_match": "position" } },
        { "action": "edit", "id": 1, "chart": { "type": "column", "series": [{ "name": "#2", "color": "#FF0011" }] } },
    ]));
    assert_eq!(coloured(&write(&b, &[]), 1, "FF0011"), ["支出"]);
}

/// Two old entries the old engine couldn't tell apart (`shared`): one tick for both, still.
#[test]
fn entries_that_share_go_together() {
    let args = json!({ "sheet": "数据", "changes": [{ "cell": "A1", "value": "一" }, { "cell": "A2", "value": "二" }], "replace": [{ "find": "丙", "with": "三" }] });
    let Some(b) = stored("shared", "预算.xlsx", &plain("甲,1\n乙,2\n丙,3\n"), "excel", "excel_edit", &args, &[("changes", 1, &[("replace", 0)]), ("changes", 0, &[]), ("replace", 0, &[])]) else { return };
    let card = b.card();
    assert!(card.items[0].unit.is_some() && card.items[0].unit == card.items[2].unit && card.items[1].unit.is_none(), "{:?}", card.items);
    assert_eq!(request(&b, &[0, 2]).unwrap()["ops"], json!([{ "action": "set_cell", "cell": "A1", "value": "一" }]));
}

#[test]
fn a_pdf_plan() {
    use engine_pdf::samples::Sample;
    let red = json!({ "red": 1.0, "green": 0.0, "blue": 0.0, "alpha": 0.5 });
    let rect = json!({ "x": 20.0, "y": 30.0, "width": 100.0, "height": 20.0 });
    let quad = json!({ "topLeft": { "x": 1.0, "y": 2.0 }, "topRight": { "x": 3.0, "y": 4.0 }, "bottomLeft": { "x": 5.0, "y": 6.0 }, "bottomRight": { "x": 7.0, "y": 8.0 } });
    let line = json!({ "width": 2.0, "color": { "red": 0.2, "green": 0.0, "blue": 1.0, "alpha": 1.0 } });
    let plan = json!({ "plan": {
        "pages": [{ "source": 0, "page": 1 }], "objects": [{ "kind": "delete", "page": 1, "id": 1 }], "info": { "title": "新名" },
        "outline": [{ "title": "A", "target": { "kind": "none" }, "children": [{ "title": "B", "target": { "kind": "page", "page": 1 }, "children": [{ "title": "C", "target": { "kind": "none" } }] }] }, { "title": "D", "target": { "kind": "none" } }],
        "fill": [{ "name": "name", "value": "Alex" }, { "name": "agree", "value": false }],
        "remove": [{ "source": 0, "page": 1, "index": 0 }],
        "add": [
            { "kind": "highlight", "source": 0, "page": 1, "rect": rect, "quads": [quad], "color": red },
            { "kind": "textBox", "source": 0, "page": 1, "rect": rect, "text": "字", "fontSize": 12, "color": red, "border": line },
            { "kind": "ink", "source": 0, "page": 1, "rect": rect, "strokes": [[{ "x": 1.0, "y": 2.0 }, { "x": 3.0, "y": 4.0 }]], "stroke": line },
            { "kind": "shape", "source": 0, "page": 1, "rect": rect, "stroke": line, "shape": { "kind": "arrow", "start": { "x": 1.0, "y": 2.0 }, "end": { "x": 3.0, "y": 4.0 } } },
            { "kind": "shape", "source": 0, "page": 1, "rect": rect, "stroke": line, "fill": red, "shape": { "kind": "rectangle" } },
        ],
    }, "flatten": true });
    let r = json!([20.0, 30.0, 100.0, 20.0]);
    assert_eq!(convert("pdf_edit", plan, &mut |_| unreachable!()).unwrap(), json!({
        "flatten": true,
        "pages": [{ "source": 0, "page": 1 }], "objects": [{ "kind": "delete", "page": 1, "id": 1 }], "info": { "title": "新名" },
        "outline": [{ "title": "A", "target": { "kind": "none" }, "depth": 0 }, { "title": "B", "target": { "kind": "page", "page": 1 }, "depth": 1 }, { "title": "C", "target": { "kind": "none" }, "depth": 2 }, { "title": "D", "target": { "kind": "none" }, "depth": 0 }],
        "fields": [{ "name": "name", "text": "Alex" }, { "name": "agree", "checked": false }],
        "marks": [
            { "kind": "remove", "source": 0, "page": 1, "index": 0 },
            { "kind": "highlight", "source": 0, "page": 1, "rect": r, "quads": [[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]], "color": "#FF000080" },
            { "kind": "textBox", "source": 0, "page": 1, "rect": r, "text": "字", "font_size": 12, "color": "#FF000080", "line_width": 2.0, "line_color": "#3300FFFF" },
            { "kind": "ink", "source": 0, "page": 1, "rect": r, "strokes": [[[1.0, 2.0], [3.0, 4.0]]], "line_width": 2.0, "line_color": "#3300FFFF" },
            { "kind": "shape", "source": 0, "page": 1, "rect": r, "shape": "arrow", "start": [1.0, 2.0], "end": [3.0, 4.0], "line_width": 2.0, "line_color": "#3300FFFF" },
            { "kind": "shape", "source": 0, "page": 1, "rect": r, "shape": "rectangle", "fill": "#FF000080", "line_width": 2.0, "line_color": "#3300FFFF" },
        ],
    }));
    // each kind through the engine: whole-call cards (one locked row)
    let pdf = |tag: &str, sample: Sample, plan: Value| {
        let b = stored(tag, "合同.pdf", &sample.generate().unwrap(), "pdf", "pdf_edit", &json!({ "plan": plan }), &[("pdf_edit", 0, &[])]).unwrap();
        assert!(b.card().items[0].locked);
        let bytes = write(&b, &[]);
        crate::youzi::pdf::open(&bytes).unwrap()
    };
    if crate::youzi::skills::enginekit::carding_for_tests().is_none() {
        return;
    }
    assert!(crate::youzi::pdf::open(&Sample::Mixed.generate().unwrap()).unwrap().page_count() > 1);
    assert_eq!(pdf("pdf-pages", Sample::Mixed, json!({ "pages": [{ "source": 0, "page": 1 }], "info": { "title": "新名" } })).page_count(), 1);
    pdf("pdf-outline", Sample::Outline, json!({ "outline": [{ "title": "A", "target": { "kind": "page", "page": 1, "y": 300 }, "children": [{ "title": "B", "target": { "kind": "page", "page": 1, "y": 200 } }] }] }));
    pdf("pdf-outline-off", Sample::Outline, json!({ "outline": [] }));
    pdf("pdf-fill", Sample::Form, json!({ "fill": [{ "name": "name", "value": "Alex" }, { "name": "agree", "value": true }] }));
    pdf("pdf-remove", Sample::Annotated, json!({ "remove": [{ "source": 0, "page": 1, "index": 0 }] }));
    pdf("pdf-marks", Sample::Mixed, json!({ "add": [
        { "kind": "highlight", "source": 0, "page": 1, "rect": rect, "quads": [{ "topLeft": { "x": 20.0, "y": 50.0 }, "topRight": { "x": 120.0, "y": 50.0 }, "bottomLeft": { "x": 20.0, "y": 30.0 }, "bottomRight": { "x": 120.0, "y": 30.0 } }], "color": red },
        { "kind": "textBox", "source": 0, "page": 1, "rect": rect, "text": "字", "fontSize": 12, "color": red, "border": line },
        { "kind": "ink", "source": 0, "page": 1, "rect": rect, "strokes": [[{ "x": 21.0, "y": 31.0 }, { "x": 90.0, "y": 45.0 }]], "stroke": line },
        { "kind": "shape", "source": 0, "page": 1, "rect": rect, "stroke": line, "shape": { "kind": "arrow", "start": { "x": 21.0, "y": 31.0 }, "end": { "x": 90.0, "y": 45.0 } } },
        { "kind": "shape", "source": 0, "page": 1, "rect": rect, "stroke": line, "fill": red, "shape": { "kind": "rectangle" } },
    ] }));
}

/// Today's requests and the tools that kept their arguments go through as they are.
#[test]
fn a_new_request_is_left_alone() {
    for (tool, args) in [
        ("excel_edit", json!({ "ops": [{ "action": "set_cell", "cell": "A1", "value": "1" }] })),
        ("excel_format", json!({ "conditional": [{ "range": "A1" }] })),
        ("excel_chart", json!({ "edits": [{ "action": "delete", "id": 1 }] })),
        ("pdf_edit", json!({ "info": { "title": "x" } })),
        ("word_edit", json!({ "edits": [{ "para": 1 }] })),
    ] {
        assert_eq!(convert(tool, args.clone(), &mut |_| unreachable!()).unwrap(), args);
    }
}
